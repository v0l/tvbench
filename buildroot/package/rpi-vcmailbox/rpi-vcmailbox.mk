RPI_VCMAILBOX_VERSION = 5c4dd6550911b84b9c58524ac1f082e1c506f0d1
RPI_VCMAILBOX_SITE = $(call github,raspberrypi,utils,$(RPI_VCMAILBOX_VERSION))
RPI_VCMAILBOX_LICENSE = BSD-3-Clause
RPI_VCMAILBOX_LICENSE_FILES = LICENCE

define RPI_VCMAILBOX_BUILD_CMDS
	$(TARGET_CC) $(TARGET_CFLAGS) $(TARGET_LDFLAGS) -o $(@D)/vcmailbox/vcmailbox $(@D)/vcmailbox/vcmailbox.c
endef

define RPI_VCMAILBOX_INSTALL_TARGET_CMDS
	$(INSTALL) -D -m 0755 $(@D)/vcmailbox/vcmailbox $(TARGET_DIR)/usr/bin/vcmailbox
endef

$(eval $(generic-package))
