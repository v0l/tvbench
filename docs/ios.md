# iOS

tvbench builds for iPad as a plain Rust binary that winit starts through `UIApplicationMain`. There is no Xcode project and no Swift host: `scripts/ios-build.sh` copies the binary into a `.app` folder with `ios/Info.plist` and signs it.

## Build

```
scripts/ios-build.sh sim       # aarch64-apple-ios-sim, ad hoc signed, for the simulator
scripts/ios-build.sh compile   # aarch64-apple-ios, compile only, no signing (what CI runs)
scripts/ios-build.sh device    # aarch64-apple-ios, signed with IOS_SIGN_IDENTITY and IOS_PROVISION
scripts/ios-install.sh         # on the Mac: unlock the keychain, build, install and launch on the iPad
```

The `ios` cargo feature is `--no-default-features --features ios`. It pulls in winit and wgpu on Metal, and leaves out lumina, FFmpeg, ALSA, arboard and direct DRM. The player is the fake player, so no video plays. Audio output control, the decoder probe and the clipboard are the stubs used for the webOS build.

A device build needs an Apple Development identity and a development provisioning profile that lists the iPad UDID. The Xcode team wildcard profile qualifies. Signing from a non interactive ssh session fails with `errSecInternalComponent`, so `ios-install.sh` asks for the Mac login password once and unlocks the keychain first.

## Info.plist

- bundle id `net.benchsuite.tvbench`, iPad only, all four orientations, status bar hidden
- `NSAppTransportSecurity` with `NSAllowsLocalNetworking`, so plain http to Jellyfin, Emby and SAT>IP boxes on the LAN works
- `NSLocalNetworkUsageDescription` and `NSBonjourServices`: on first launch iPadOS asks whether tvbench may find devices on the local network, with the usage text from the plist
- `UIBackgroundModes` audio, for playback once a player exists

## Touch

The setup flow skips the Wifi step because the device owns its network. A swipe in from the left edge and a two finger tap both send Back, which is back everywhere a remote or keyboard has it (`glass_bench_core::input::Input`, covered by unit tests).

## Verified

- built for aarch64-apple-ios-sim and aarch64-apple-ios on the Mac (about 26 MB release binary, 100 s clean)
- ran in the iPad Air 11-inch (M2) simulator: first frame renders through Metal at 1640x2310, the first run setup screen draws and fits portrait
- ran on the iPad Air 5th generation (iPadOS 27.2.1): installed signed with the Apple Development identity, launched, first frame drew through Metal at 2360x1590 pixels; the idle home screen holds 60 fps (16.7 ms median, 16.8 ms p95, no GPU busy alert) with two frames in flight; with one frame in flight it ran at 30 fps and raised the alert

## Not verified

- touch back gestures, hardware keyboard, rotation and safe areas are not checked on the iPad
- no video: the player is a stub until FFmpeg and hardware decode exist for iOS
