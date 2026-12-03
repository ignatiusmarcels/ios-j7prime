//! `j7tool`: Samsung Galaxy J7 Prime (`SM-G610F` / `on7xelte`, Exynos 7870) host tooling.
//!
//! Built on top of `akshaynexus/OneiOS` crates (`oneios-common`, `oneios-ksym`, `oneios-sym`,
//! `oneios-a64`, `oneios-image`, `oneios-tweaks`, `oneios-ios`, MIT) and `crates.io` libraries.
//! Standard IPSW fetching, APFS extraction, Mach-O signing, DWARF/DSC symbolication, and sparse
//! image conversion belong in `oneios-tool` and `op10tool`; this binary holds only the
//! `on7xelte`-specific S-Boot image wrapper, TWRP extent library writer, sanitized ADB hardware
//! probe, and `J7XNU001` boot-log inspector.
//!
//! SPDX-License-Identifier: MIT

use anyhow::{bail, ensure, Context, Result};
use clap::{Parser, Subcommand};
use serde::Serialize;
use sha1::Digest as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SBOOT_PAGE: usize = 2048;
const SWEETGL_BLOCK: u64 = 4096;
const SWEETGL_SIZE: usize = 64 << 20;

#[derive(Parser)]
#[command(name = "j7tool", version, about = "Galaxy J7 Prime (SM-G610F / on7xelte) iOS port host tool")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Wrap a kernel/shim binary and Samsung DTBH image into an SM-G610F S-Boot boot.img
    Bootimg {
        #[arg(long)]
        kernel: PathBuf,
        #[arg(long)]
        dt: PathBuf,
        #[arg(long)]
        ramdisk: Option<PathBuf>,
        #[arg(long, default_value = "console=null")]
        cmdline: String,
        #[arg(long, default_value = "ios-j7xnu")]
        name: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Write a 64 MiB sweetgl.dylib into reserved HFS+/image extents over TWRP ADB and verify SHA-256
    PushLib {
        lib: PathBuf,
        extents: PathBuf,
        #[arg(long, default_value = "adb")]
        adb: String,
        #[arg(long, default_value = "/dev/block/by-name/USERDATA")]
        dev: String,
    },
    /// Read sanitized hardware & unlock facts from a connected SM-G610F over ADB (no serials/IMEIs)
    AdbAudit {
        #[arg(long, default_value = "adb")]
        adb: String,
    },
    /// Inspect a pulled J7 Prime boot/console log and locate XNU panic headers via oneios-common
    Bootlog {
        log_file: PathBuf,
    },
}

fn sha256_hex(data: &[u8]) -> String {
    #[cfg(unix)]
    {
        return oneios_common::sha256_hex(data);
    }
    #[cfg(not(unix))]
    {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(data))
    }
}

fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        return oneios_common::atomic_write(path, data);
    }
    #[cfg(not(unix))]
    {
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".tmp{}", std::process::id()));
        fs::write(&tmp, data).with_context(|| format!("write {}", path.display()))?;
        fs::rename(&tmp, path).with_context(|| format!("rename {}", path.display()))?;
        Ok(())
    }
}

fn has_panic_head(line: &str) -> bool {
    #[cfg(unix)]
    {
        return oneios_common::panic_head(line).is_some();
    }
    #[cfg(not(unix))]
    {
        line.contains("panic(cpu ") || line.trim_start().starts_with("anic(cpu ")
    }
}

fn align_up(n: usize, page: usize) -> usize {
    n.div_ceil(page) * page
}

fn pad_page(mut data: Vec<u8>, page: usize) -> Vec<u8> {
    data.resize(align_up(data.len(), page), 0);
    data
}

fn cmd_bootimg(
    kernel_path: &Path,
    dt_path: &Path,
    ramdisk_path: Option<&Path>,
    cmdline: &str,
    name: &str,
    output: &Path,
) -> Result<()> {
    let kernel = fs::read(kernel_path).with_context(|| format!("read {}", kernel_path.display()))?;
    let ramdisk = match ramdisk_path {
        Some(p) => fs::read(p).with_context(|| format!("read {}", p.display()))?,
        None => vec![0u8; 0x77],
    };
    let dt = fs::read(dt_path).with_context(|| format!("read {}", dt_path.display()))?;
    ensure!(dt.starts_with(b"DTBH"), "dt image must start with Samsung DTBH magic");

    let mut hdr = vec![0u8; SBOOT_PAGE];
    hdr[0..8].copy_from_slice(b"ANDROID!");
    let fields: [u32; 9] = [
        kernel.len() as u32,
        0x1000_8000,
        ramdisk.len() as u32,
        0x1100_0000,
        0,
        0x10f0_0000,
        0x1000_0100,
        SBOOT_PAGE as u32,
        dt.len() as u32,
    ];
    for (i, v) in fields.iter().enumerate() {
        let off = 8 + i * 4;
        hdr[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    // Exynos S-Boot header magic/version slot at offset 44.
    hdr[44..48].copy_from_slice(&0x1004_0144u32.to_le_bytes());

    let name_bytes = name.as_bytes();
    let name_len = name_bytes.len().min(15);
    hdr[48..48 + name_len].copy_from_slice(&name_bytes[..name_len]);

    let cmd_bytes = cmdline.as_bytes();
    let cmd_len = cmd_bytes.len().min(511);
    hdr[64..64 + cmd_len].copy_from_slice(&cmd_bytes[..cmd_len]);

    let mut hasher = sha1::Sha1::new();
    for blob in [&kernel, &ramdisk, &dt] {
        hasher.update(blob);
        hasher.update((blob.len() as u32).to_le_bytes());
    }
    let digest = hasher.finalize();
    hdr[576..576 + digest.len()].copy_from_slice(&digest);

    let k_len = kernel.len();
    let r_len = ramdisk.len();
    let d_len = dt.len();

    let mut image = hdr;
    image.extend_from_slice(&pad_page(kernel, SBOOT_PAGE));
    image.extend_from_slice(&pad_page(ramdisk, SBOOT_PAGE));
    image.extend_from_slice(&pad_page(dt, SBOOT_PAGE));
    image.extend_from_slice(b"SEANDROIDENFORCE");

    let sha256 = sha256_hex(&image);
    atomic_write(output, &image)?;
    println!(
        "{}: {} bytes (kernel {:#x}, ramdisk {:#x}, dt {:#x}, sha256 {})",
        output.display(),
        image.len(),
        k_len,
        r_len,
        d_len,
        &sha256[..16]
    );
    Ok(())
}

fn run_adb(adb: &str, args: &[&str], check: bool) -> Result<String> {
    let out = Command::new(adb)
        .args(args)
        .output()
        .with_context(|| format!("failed to run `{adb}`"))?;
    if check && !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        bail!("adb {} failed: {}", args.join(" "), stderr.trim().if_empty(stdout.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

trait StrFallback<'a> {
    fn if_empty(self, fallback: &'a str) -> &'a str;
}
impl<'a> StrFallback<'a> for &'a str {
    fn if_empty(self, fallback: &'a str) -> &'a str {
        if self.is_empty() { fallback } else { self }
    }
}

fn cmd_push_lib(lib_path: &Path, extents_path: &Path, adb: &str, dev_arg: &str) -> Result<()> {
    let ext_text = fs::read_to_string(extents_path).with_context(|| format!("read {}", extents_path.display()))?;
    let mut extents = Vec::new();
    for line in ext_text.lines().filter(|l| !l.trim().is_empty()) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        ensure!(parts.len() == 2, "extents file must contain 'START COUNT' lines");
        let start: u64 = parts[0].parse()?;
        let count: u64 = parts[1].parse()?;
        extents.push((start, count));
    }
    ensure!(!extents.is_empty(), "extents file is empty");

    let data = fs::read(lib_path).with_context(|| format!("read {}", lib_path.display()))?;
    let total_blocks: u64 = extents.iter().map(|(_, c)| *c).sum();
    ensure!(
        data.len() == SWEETGL_SIZE && total_blocks * SWEETGL_BLOCK == SWEETGL_SIZE as u64,
        "{} must be exactly 64 MiB and extents must cover 64 MiB",
        lib_path.display()
    );
    let expected_sha = sha256_hex(&data);

    let devs = run_adb(adb, &["devices"], true)?;
    ensure!(devs.lines().skip(1).any(|l| l.contains("\tdevice") || l.contains("\trecovery")), "no ADB device/recovery attached");
    let mounts = run_adb(adb, &["shell", "mount"], false)?;
    ensure!(!mounts.contains(" /data "), "/data is mounted: unmount it in TWRP first");

    let dev = run_adb(adb, &["shell", &format!("readlink -f {dev_arg}")], true)?.trim().to_string();
    ensure!(dev.starts_with("/dev/block/"), "cannot resolve {dev_arg}: {dev}");

    let tmp_dir = std::env::temp_dir().join(format!("j7push-{}", std::process::id()));
    fs::create_dir_all(&tmp_dir)?;
    let probe_path = tmp_dir.join("probe");
    run_adb(
        adb,
        &[
            "shell",
            &format!("dd if={dev} bs={SWEETGL_BLOCK} skip={} count=1 of=/tmp/j7probe 2>/dev/null", extents[0].0),
        ],
        true,
    )?;
    run_adb(adb, &["pull", "/tmp/j7probe", probe_path.to_str().unwrap()], true)?;
    let probe = fs::read(&probe_path)?;
    ensure!(
        probe.starts_with(b"J7GLHOLD") || probe.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]),
        "first extent does not hold J7GLHOLD placeholder or Mach-O 64 magic; refusing to write"
    );

    let mut write_lines = Vec::new();
    let mut read_lines = vec!["rm -f /tmp/j7back*".to_string()];
    let mut off = 0u64;
    for (i, (start, count)) in extents.iter().enumerate() {
        write_lines.push(format!(
            "dd if=/tmp/sweetgl.dylib of={dev} bs={SWEETGL_BLOCK} skip={off} seek={start} count={count} || exit 1"
        ));
        read_lines.push(format!(
            "dd if={dev} of=/tmp/j7back{i} bs={SWEETGL_BLOCK} skip={start} count={count} || exit 1"
        ));
        off += count;
    }
    for (name, lines) in [("j7write.sh", write_lines), ("j7read.sh", read_lines)] {
        let p = tmp_dir.join(name);
        fs::write(&p, lines.join("\n") + "\n")?;
        run_adb(adb, &["push", p.to_str().unwrap(), &format!("/tmp/{name}")], true)?;
    }
    println!("pushing 64 MiB library (sha256 {})...", &expected_sha[..16]);
    run_adb(adb, &["push", lib_path.to_str().unwrap(), "/tmp/sweetgl.dylib"], true)?;
    let write_rc = run_adb(adb, &["shell", "sh /tmp/j7write.sh; echo RC=$?"], true)?;
    ensure!(write_rc.lines().any(|l| l.trim() == "RC=0"), "j7write.sh failed:\n{write_rc}");
    let _ = run_adb(adb, &["shell", "sync; echo 3 > /proc/sys/vm/drop_caches"], false);
    let read_rc = run_adb(adb, &["shell", "sh /tmp/j7read.sh; echo RC=$?"], true)?;
    ensure!(read_rc.lines().any(|l| l.trim() == "RC=0"), "j7read.sh failed:\n{read_rc}");

    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    for i in 0..extents.len() {
        let part = tmp_dir.join(format!("back{i}"));
        run_adb(adb, &["pull", &format!("/tmp/j7back{i}"), part.to_str().unwrap()], true)?;
        sha2::Digest::update(&mut hasher, &fs::read(&part)?);
    }
    let _ = run_adb(adb, &["shell", "rm -f /tmp/sweetgl.dylib /tmp/j7back* /tmp/j7probe /tmp/j7write.sh /tmp/j7read.sh"], false);
    let _ = fs::remove_dir_all(&tmp_dir);

    let got_sha = hex::encode(sha2::Digest::finalize(hasher));
    ensure!(got_sha == expected_sha, "READ-BACK MISMATCH: expected {}, got {}", &expected_sha[..16], &got_sha[..16]);
    println!("VERIFY OK: {} written to {dev}", &expected_sha[..16]);
    Ok(())
}

#[derive(Serialize)]
struct SanitizedAudit {
    model: String,
    codename: String,
    soc: String,
    bootloader: String,
    android_release: String,
    oem_unlock_supported: String,
    oem_unlock_allowed: String,
    warranty_bit: String,
    gpu_info: String,
    sdio_wifi_ids: String,
}

fn cmd_adb_audit(adb: &str) -> Result<()> {
    let prop = |k: &str| -> Result<String> {
        Ok(run_adb(adb, &["shell", "getprop", k], true)?.trim().to_string())
    };
    let gpu = run_adb(adb, &["shell", "cat /sys/devices/11400000.mali/gpuinfo 2>/dev/null"], false)?
        .trim()
        .to_string();
    let sdio = run_adb(
        adb,
        &["shell", "cat /sys/bus/sdio/devices/mmc1:0001:1/vendor /sys/bus/sdio/devices/mmc1:0001:1/device 2>/dev/null"],
        false,
    )?
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(":");

    let audit = SanitizedAudit {
        model: prop("ro.product.model")?,
        codename: prop("ro.product.device")?,
        soc: prop("ro.chipname")?,
        bootloader: prop("ro.bootloader")?,
        android_release: prop("ro.build.version.release")?,
        oem_unlock_supported: prop("ro.oem_unlock_supported")?,
        oem_unlock_allowed: prop("sys.oem_unlock_allowed")?,
        warranty_bit: prop("ro.boot.warranty_bit")?,
        gpu_info: gpu,
        sdio_wifi_ids: sdio,
    };
    let raw_json = serde_json::to_string(&audit)?;
    let ordered: oneios_json::Value = serde_json::from_str(&raw_json)?;
    print!("{}", oneios_json::to_pretty(&ordered));
    Ok(())
}

fn cmd_bootlog(path: &Path) -> Result<()> {
    let raw = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    if let Some(pos) = raw.windows(8).position(|w| w == b"J7XNU001") {
        println!("Found J7XNU001 loader marker at byte offset {pos:#x}");
    }
    let text = String::from_utf8_lossy(&raw);
    let mut panics = 0usize;
    for (idx, line) in text.lines().enumerate() {
        if has_panic_head(line) {
            panics += 1;
            println!("line {}: PANIC -> {}", idx + 1, line.trim());
        } else if line.contains("J7 G3D") || line.contains("A5XELTE CPU") || line.contains("SWEET SURF") {
            println!("line {}: {}", idx + 1, line.trim());
        }
    }
    println!("Scanned {} bytes ({} panic header(s) detected; symbolize with `oneios-tool sym kernel`)", raw.len(), panics);
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Bootimg { kernel, dt, ramdisk, cmdline, name, output } => {
            cmd_bootimg(&kernel, &dt, ramdisk.as_deref(), &cmdline, &name, &output)
        }
        Cmd::PushLib { lib, extents, adb, dev } => cmd_push_lib(&lib, &extents, &adb, &dev),
        Cmd::AdbAudit { adb } => cmd_adb_audit(&adb),
        Cmd::Bootlog { log_file } => cmd_bootlog(&log_file),
    }
}
