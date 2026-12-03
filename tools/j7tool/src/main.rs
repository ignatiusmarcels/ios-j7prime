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
    /// Offline check of an S-Boot boot.img, J7XNPAY1 kernel Image or SWEETXNU payload before flashing
    Inspect {
        path: PathBuf,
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
        Cmd::Inspect { path } => cmd_inspect(&path),
    }
}

// SWEETXNU layout (tools/mkpayload.py): magic[8], u32 version, u32 nsegs, 7x u64 at 0x10,
// cmdline[608] at 0x48, segment table {vmaddr, vmsize, file_off, file_size} at 0x2a8.
const SWEET_CMDLINE: usize = 0x48;
const SWEET_CMDLINE_LEN: usize = 608;
const SWEET_SEG_TABLE: usize = 0x2a8;
const J7XNPAY_OFFSET: usize = 0x2000;

fn rd_u32(b: &[u8], off: usize) -> Result<u32> {
    let s = b.get(off..off + 4).with_context(|| format!("truncated u32 at {off:#x}"))?;
    Ok(u32::from_le_bytes(s.try_into().unwrap()))
}

fn rd_u64(b: &[u8], off: usize) -> Result<u64> {
    let s = b.get(off..off + 8).with_context(|| format!("truncated u64 at {off:#x}"))?;
    Ok(u64::from_le_bytes(s.try_into().unwrap()))
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

fn page_up(n: usize) -> usize {
    n.div_ceil(SBOOT_PAGE) * SBOOT_PAGE
}

fn inspect_sweetxnu(p: &[u8]) -> Result<serde_json::Value> {
    ensure!(p.get(..8) == Some(b"SWEETXNU".as_slice()), "payload lacks SWEETXNU magic");
    let version = rd_u32(p, 8)?;
    let nsegs = rd_u32(p, 12)? as usize;
    ensure!(nsegs > 0 && nsegs < 64, "implausible segment count {nsegs}");
    let f: Vec<u64> = (0..7).map(|i| rd_u64(p, 0x10 + 8 * i)).collect::<Result<_>>()?;
    let (virt_base, entry, adt_off, adt_size, kernel_end, phys_base, mem_size) =
        (f[0], f[1], f[2] as usize, f[3] as usize, f[4], f[5], f[6]);
    let cmdline = cstr(p.get(SWEET_CMDLINE..SWEET_CMDLINE + SWEET_CMDLINE_LEN).context("truncated cmdline")?);
    let mut segs = Vec::new();
    for i in 0..nsegs {
        let o = SWEET_SEG_TABLE + 32 * i;
        let (va, vs, fo, fs) = (rd_u64(p, o)?, rd_u64(p, o + 8)?, rd_u64(p, o + 16)? as usize, rd_u64(p, o + 24)? as usize);
        ensure!(fo + fs <= p.len(), "segment {i} file range {fo:#x}+{fs:#x} exceeds payload");
        ensure!(fs as u64 <= vs, "segment {i} file size exceeds vm size");
        segs.push(serde_json::json!({
            "vmaddr": format!("{va:#x}"), "vmsize": format!("{vs:#x}"),
            "file_off": format!("{fo:#x}"), "file_size": format!("{fs:#x}"),
            "phys": format!("{:#x}", va.wrapping_sub(virt_base).wrapping_add(phys_base)),
        }));
    }
    ensure!(adt_off + adt_size <= p.len(), "ADT range exceeds payload");
    let adt = &p[adt_off..adt_off + adt_size];
    // ADT property: name[32], u32 length, value. RAMDisk = <phys u64, size u64>.
    let ramdisk = adt.windows(8).position(|w| w == b"RAMDisk\0").and_then(|i| {
        let pa = rd_u64(adt, i + 36).ok()?;
        let sz = rd_u64(adt, i + 44).ok()?;
        Some(serde_json::json!({ "phys": format!("{pa:#x}"), "size": format!("{sz:#x}") }))
    });
    let mut warnings = Vec::new();
    let rd_arg = cmdline.split_whitespace().find(|t| t.starts_with("rd="));
    match (&ramdisk, rd_arg) {
        (Some(_), Some("rd=md0")) => {}
        (Some(_), _) => warnings.push("RAMDisk present but cmdline lacks rd=md0".to_string()),
        (None, Some("rd=md0")) => warnings.push("cmdline has rd=md0 but no RAMDisk in ADT".to_string()),
        _ => {}
    }
    if kernel_end.wrapping_sub(virt_base) > mem_size {
        warnings.push("kernel_end lies outside the ADT DRAM window".to_string());
    }
    Ok(serde_json::json!({
        "format": "SWEETXNU", "version": version, "size": p.len(), "sha256": sha256_hex(p),
        "virt_base": format!("{virt_base:#x}"), "entry": format!("{entry:#x}"),
        "kernel_end": format!("{kernel_end:#x}"), "phys_base": format!("{phys_base:#x}"),
        "mem_size": format!("{mem_size:#x}"), "adt_off": format!("{adt_off:#x}"),
        "adt_size": format!("{adt_size:#x}"), "cmdline": cmdline, "segments": segs,
        "ramdisk": ramdisk, "warnings": warnings,
    }))
}

fn inspect_image(k: &[u8]) -> Result<serde_json::Value> {
    ensure!(k.get(56..60) == Some(b"ARMd".as_slice()), "kernel lacks ARM64 Image magic ARMd");
    let image_size = rd_u64(k, 16)?;
    let mut v = serde_json::json!({
        "format": "ARM64 Image", "size": k.len(), "sha256": sha256_hex(k),
        "text_offset": format!("{:#x}", rd_u64(k, 8)?), "image_size": format!("{image_size:#x}"),
        "flags": format!("{:#x}", rd_u64(k, 24)?),
    });
    if k.get(J7XNPAY_OFFSET..J7XNPAY_OFFSET + 8) == Some(b"J7XNPAY1".as_slice()) {
        let len = rd_u64(k, J7XNPAY_OFFSET + 8)? as usize;
        let start = J7XNPAY_OFFSET + 16;
        let payload = k.get(start..start + len).context("J7XNPAY1 length exceeds kernel Image")?;
        v["j7xnpay1_len"] = serde_json::json!(len);
        v["payload"] = inspect_sweetxnu(payload)?;
        if (image_size as usize) < start + len {
            v["warnings"] = serde_json::json!(["Image image_size is smaller than the embedded payload"]);
        }
    } else {
        v["payload"] = serde_json::Value::Null;
    }
    Ok(v)
}

fn inspect_bootimg(b: &[u8]) -> Result<serde_json::Value> {
    let ksize = rd_u32(b, 8)? as usize;
    let rsize = rd_u32(b, 16)? as usize;
    let page = rd_u32(b, 36)? as usize;
    let dtsize = rd_u32(b, 40)? as usize;
    ensure!(page == SBOOT_PAGE, "unexpected page size {page}");
    let k_off = page;
    let r_off = k_off + page_up(ksize);
    let d_off = r_off + page_up(rsize);
    let end = d_off + page_up(dtsize);
    ensure!(end <= b.len(), "boot.img truncated: needs {end:#x}, have {:#x}", b.len());
    let kernel = &b[k_off..k_off + ksize];
    let ramdisk = &b[r_off..r_off + rsize];
    let dt = &b[d_off..d_off + dtsize];
    let mut h = sha1::Sha1::new();
    for part in [kernel, ramdisk, dt] {
        h.update(part);
        h.update((part.len() as u32).to_le_bytes());
    }
    let id_ok = h.finalize().as_slice() == &b[576..596];
    let mut warnings = Vec::new();
    if dt.get(..4) != Some(b"DTBH".as_slice()) {
        warnings.push("dt section lacks DTBH magic".to_string());
    }
    if !id_ok {
        warnings.push("header SHA-1 id does not match sections".to_string());
    }
    if b.get(end..end + 16) != Some(b"SEANDROIDENFORCE".as_slice()) {
        warnings.push("SEANDROIDENFORCE trailer missing".to_string());
    }
    let kernel_info = if kernel.get(56..60) == Some(b"ARMd".as_slice()) {
        inspect_image(kernel)?
    } else {
        serde_json::json!({ "format": "raw", "size": ksize, "sha256": sha256_hex(kernel) })
    };
    Ok(serde_json::json!({
        "format": "S-Boot ANDROID!", "size": b.len(), "sha256": sha256_hex(b),
        "name": cstr(&b[48..64]), "cmdline": cstr(&b[64..576]),
        "kernel_addr": format!("{:#x}", rd_u32(b, 12)?), "ramdisk_size": rsize,
        "dt_size": dtsize, "dt_entries": if dt.get(..4) == Some(b"DTBH".as_slice()) { rd_u32(dt, 8).ok() } else { None },
        "sha1_id_ok": id_ok, "kernel": kernel_info, "warnings": warnings,
    }))
}

fn cmd_inspect(path: &Path) -> Result<()> {
    let data = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let v = match data.get(..8) {
        Some(b"ANDROID!") => inspect_bootimg(&data)?,
        Some(b"SWEETXNU") => inspect_sweetxnu(&data)?,
        _ if data.get(56..60) == Some(b"ARMd".as_slice()) => inspect_image(&data)?,
        _ => bail!("{}: not an S-Boot boot.img, ARM64 Image or SWEETXNU payload", path.display()),
    };
    println!("{}", serde_json::to_string_pretty(&v)?);
    Ok(())
}
