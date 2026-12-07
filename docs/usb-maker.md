# USB and SD card maker

Crate `crates/tvbench-usb` holds the reusable "make a tvbench USB or SD card" action for the bench-suite launcher. It is an egui_bench panel, `tvbench_usb::ui::Maker`, built on `tvbench-flash`.

Steps in the panel: pick the latest release (downloaded, optionally checked against a sha256) or an image file, choose a removable device (the `tvbench-flash` policy refuses system, NVMe, ZFS, RAID and oversized disks, and the panel shows why), confirm in a modal, then write and verify. Not root: the write runs `tvbench-flash write IMAGE DEVICE --yes-device DEVICE` through `pkexec` and the panel reads its progress. Root: it unmounts and writes in process.

The bench-suite repo is not in this checkout, so the launcher registration is filed as an issue in that project. `TOOL_ID`, `TOOL_TITLE` and `TOOL_SUMMARY` in the crate are what a registry entry needs.

Tests: `cargo test -p tvbench-usb` covers the device list, write and verify onto a loop file, size refusal, stop, download with a checksum and a bad checksum against a local server, and layout at 1000 and 390 px wide. `TVBENCH_SAVE_SHOTS=1` with `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json` rewrites `docs/screens/usb_maker_*.png`.

The release URL in `source.rs` points at the public repo `github.com/v0l/tvbench`, where no release exists yet. A 404 shows "no release published yet" in the panel and leaves no file behind. The erase modal needs the device path typed before the button works. A real card write was not done.
