TVBENCH_VERSION = local
TVBENCH_SITE = $(BR2_EXTERNAL_TVBENCH_PATH)/..
TVBENCH_SITE_METHOD = local
TVBENCH_SUBDIR = crates/tv-app
TVBENCH_LICENSE = MIT
TVBENCH_LICENSE_FILES = LICENSE
TVBENCH_OVERRIDE_SRCDIR_RSYNC_EXCLUSIONS = \
	--exclude=/target --exclude=/out --exclude=/buildroot --exclude=/docs
TVBENCH_DEPENDENCIES = host-rustc cage mesa3d vulkan-loader gstreamer1 gst1-plugins-base gst1-plugins-good gst1-plugins-bad gst1-libav network-manager seatd xkeyboard-config
TVBENCH_CARGO_BUILD_OPTS = --features direct-drm
TVBENCH_CARGO_ENV = \
	CARGO_PROFILE_RELEASE_LTO=thin \
	CARGO_PROFILE_RELEASE_CODEGEN_UNITS=4 \
	CARGO_PROFILE_RELEASE_OPT_LEVEL=3

define TVBENCH_VENDOR_SOURCES
	mkdir -p $(@D)/.cargo $(BR_CARGO_HOME)
	cd $(@D) && $(TARGET_MAKE_ENV) $(HOST_PKG_CARGO_ENV) \
		cargo vendor --locked VENDOR > .cargo/config.toml
endef
TVBENCH_PRE_CONFIGURE_HOOKS += TVBENCH_VENDOR_SOURCES

define TVBENCH_INSTALL_BENCH_SCENARIOS
	$(INSTALL) -d -m 0755 $(TARGET_DIR)/usr/share/tvbench/bench
	$(INSTALL) -m 0644 $(@D)/dist/bench/*.toml $(TARGET_DIR)/usr/share/tvbench/bench/
endef
TVBENCH_POST_INSTALL_TARGET_HOOKS += TVBENCH_INSTALL_BENCH_SCENARIOS

$(eval $(cargo-package))
