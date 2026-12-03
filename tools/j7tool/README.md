# `j7tool` — Galaxy J7 Prime (`SM-G610F` / `on7xelte`) Rust Host Tool

MIT-licensed Rust CLI for `SM-G610F` (`on7xelte`, Exynos 7870) tasks that are specific to Samsung S-Boot and J7 Prime hardware.

## Credits & Upstream Crates

Rather than reimplementing general iOS / XNU / sparse-image / symbolication logic, this workspace imports and pairs with:

- **[akshaynexus/OneiOS](https://github.com/akshaynexus/OneiOS)** (MIT) — `oneios-common`, `oneios-json`, `oneios-ksym`, `oneios-sym`, `oneios-a64`, and (on Linux/macOS builders) `oneios-image`, `oneios-tweaks`, `oneios-ios`, `oneios-ioslog`, plus the standalone `oneios-tool` CLI (`cargo install --git https://github.com/akshaynexus/OneiOS oneios-tool`).
- **[akshaynexus/iOSPlus10](https://github.com/akshaynexus/iOSPlus10)** (MIT) — `op10tool` CLI (`cargo install --git https://github.com/akshaynexus/iOSPlus10 op10tool`) for `img2simg`/`simg2img`, `hfs-size --trim`, `ipsw-get`, and `im4p`.
- **`crates.io`** — `clap`, `anyhow`, `serde`, `serde_json`, `sha1`, `sha2`, `flate2`, `lzfse_rust`, `plist`, `object`.

## Subcommands

```sh
# Sanitized ADB hardware & OEM-unlock check (redacts serials/IMEIs)
cargo run --manifest-path tools/j7tool/Cargo.toml -- adb-audit

# Wrap shim/kernel + Samsung DTBH into an SM-G610F S-Boot boot.img (SEANDROIDENFORCE trailer)
cargo run --manifest-path tools/j7tool/Cargo.toml -- bootimg \
    --kernel out/xnu_boot.bin --dt device/on7xelte.dtbh --ramdisk out/payload.bin -o out/j7-xnu-boot.img

# Push 64 MiB sweetgl.dylib into reserved extents over TWRP ADB with SHA-256 readback check
cargo run --manifest-path tools/j7tool/Cargo.toml -- push-lib sweetgl.dylib sweetgl-extents.txt

# Scan a pulled console/pstore dump for J7XNU001 markers, GPU lines, and XNU panic headers
cargo run --manifest-path tools/j7tool/Cargo.toml -- bootlog last_kmsg.txt
```
