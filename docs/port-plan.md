# Galaxy J7 Prime (`SM-G610F` / `on7xelte`) — Port Plan & Hardware Inventory

Repository: `ignatiusmarcels/ios-j7prime`  
Tracker page: <https://hackios.appaiproxy.com/device/j7-prime>  
Base: fork of [`hoaan1911/ios-on7xelte`](https://github.com/hoaan1911/ios-on7xelte) (`main` @ `a264409`), adapting drivers and patches from [`wardevsa/ios-a5xelte`](https://github.com/wardevsa/ios-a5xelte) (`herolte`), [`egemengunel/ios-a5xelte`](https://github.com/egemengunel/ios-a5xelte) (`gracerlte`), [`Scion-Project/scion-kernel`](https://github.com/Scion-Project/scion-kernel), and host crates from [`akshaynexus/OneiOS`](https://github.com/akshaynexus/OneiOS) & [`akshaynexus/iOSPlus10`](https://github.com/akshaynexus/iOSPlus10).

## Verified Hardware (`SM-G610F`, `on7xelte`, Exynos 7870)

Measured via ADB sysfs on `SM-G610F` (`G610FDXS1CTE2`, Android 8.1.0, Linux 3.18.14) and cross-checked with mainline `exynos7870-on7xelte.dts`:

- **SoC / CPU:** Samsung Exynos 7870 (`S5E7870`), 8× Cortex-A53 r0p4 (`0xd03`), two 4-core clusters (`MPIDR 0..3`, `0x100..0x103`) up to 1.586 GHz; ARMv8.0-A (`4 KiB` pages only, no PAC/LSE/FP16); GIC-400 (`0x104e1000` / `0x104e2000`); 26 MHz timer.
- **GPU:** ARM Mali-T830 MP1 (`r0p1`, `GPU_ID = 0x08300010`, Midgard 4th-gen, 1 shader core, 3 job slots, 8 AS, up to 900 MHz), MMIO `0x11400000` (`11400000.mali`). Open driver: Mesa Panfrost.
- **RAM & Storage:** 3 GB LPDDR3 (~2.7 GiB usable); 32 GB eMMC 5.1 (`mmcblk0`) on DesignWare `13540000.dwmmc0`.
- **Display:** 1080×1920 PLS TFT LCD, Exynos DECON (`14830000.decon_fb`) + MIPI DSIM (`14800000.dsim`) + ISL98611 bias (`i2c-10 @ 0x29`), S-Boot framebuffer scanout at `0x67000000` (`stride = 4320`).
- **Input:** Synaptics RMI4 touchscreen (`i2c-5 @ 0x70`), Melfas MIP4 capacitive touchkeys (`i2c-9 @ 0x49`), GPIO Home/Power/Volume, EgisTec ET510 fingerprint sensor.
- **PMIC & Battery:** Samsung S2MPU05 PMIC (`hsi2c-0 @ 0x66`), S2MU005 charger (`i2c-4 @ 0x3d`), S2MU005 fuel gauge (`i2c-6 @ 0x3b`).
- **Wi-Fi & Bluetooth:** Broadcom BCM43430A1 (`0x02d0:0xa9a6`) over SDIO (`13550000.dwmmc1` `mmc1:0001:1/2`) + UART Bluetooth 4.1.
- **Audio:** Exynos LPSS/I2S (`148f0000.lpass`, `148a0000.i2s`, `Universal7870-I2S`) + Samsung COD3026X codec (`hsi2c-0 @ 0x04`).
- **Sensors:** STMicro K2HH accelerometer (`i2c-7 @ 0x1d`), Sensortek STK3013 proximity/ALS (`i2c-8 @ 0x48`).

## Planned Milestone Order

1. **Phase 0 — Backup & Non-Destructive Boot Prep:** Preserve `EFS` (`p3`), `CPEFS` (`p4`), `m9kefs1–3` (`p5–7`), `PARAM` (`p9`), stock `BOOT` (`p10`), and `PERSISTENT`/`PERSDATA`/`STEADY` (`p17–19`) off-device via TWRP.
2. **Phase 1 — Memory Map, Board Identity & Watchdog (`rd=md0`):** Verify `on7xelte` DRAM carveouts, `iPhone10,2` (`d21ap`) / `iPhone10,1` (`d20ap`) `/product` ADT node, 8-core SMP @ 1.586 GHz (`0406`/`0409`), and Exynos hardware watchdog fail-safe (`egemengunel/ios-a5xelte` `0437`–`0438`).
3. **Phase 2 — Display Pacing & Scaling:** Tear-free 60 Hz double-buffered scanout at `0x67000000` (`0381`, `0408`, `wardevsa/ios-a5xelte` `0322`–`0323`, `0338`).
4. **Phase 3 — Dual-Boot Extent-Pinned Storage:** Build iOS 16.7.16 root using `oneios-tool` / `op10tool` (`BTAudioHALPlugin` removed, widget caps, 64 MiB `sweetgl.dylib` extent slot) targeting an extent-pinned image inside `/data` to preserve Android.
5. **Phase 4 — Input & Fuel Gauge:** Verify `rmi4` (`i2c-5 @ 0x70`), `mip4_tk` (`i2c-9 @ 0x49`), physical Home button (`home-button-type = 1`), and `s2mu005-fuelgauge` (`i2c-6 @ 0x3b`).
6. **Phase 5 — Mali-T830 MP1 OpenGL ES Acceleration:** Finish `J7MaliUserClient` IRQ sleep-wait (`wardevsa` `0333`–`0334` + `0407`) + `sweetgl.dylib` (EAGL -> Mesa Panfrost Midgard) UI compositing in `backboardd`; evaluate `AppleVideoToolboxParavirtualizationDriver` (`akshaynexus/OneiOS` `codec/`) + Exynos MFC for HEVC widget snapshots.
7. **Phase 6 — Broadcom `BCM43430A1` SDIO Wi-Fi & UART Bluetooth:** Port `dwmmc1` SDIO backplane firmware load + `wardevsa/ios-a5xelte` (`0308`–`0315`) / `Scion` `brcmfmac` + `Apple80211` `en0` WPA2 stack, and `egemengunel` `0432`–`0436` UART HCI Bluetooth bridge.
8. **Phase 7 — Exynos I2S + `COD3026X` Audio & Thermal Governor:** Port `wardevsa` `gpu/hakios-audio` (`0278`–`0303`) with clean-room `COD3026X` (`hsi2c-0 @ 0x04`) setup and Exynos TMU / idle load governor (`0331`, `0469`–`0470`).

*Current status on this unit (2026-12-03): repository and tooling initialized; not booted on this phone yet.*
