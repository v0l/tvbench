use tvbench_flash::device::{
    Policy, Reason, Verdict, find_disk, judge, parse_listing, unmount_plan,
};

const LISTING: &str = r#"{"blockdevices":[
{"name":"sda","path":"/dev/sda","size":10000831348736,"type":"disk","rm":false,"ro":false,"tran":"usb","model":"WDC WD101KRYZ","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"sda1","path":"/dev/sda1","size":10000820862976,"type":"part","rm":false,"ro":false,"tran":null,"model":null,"fstype":"zfs_member","label":"core","mountpoints":[null]}]},
{"name":"sde","path":"/dev/sde","size":0,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Multi-Reader","fstype":null,"label":null,"mountpoints":[null]},
{"name":"sdh","path":"/dev/sdh","size":127865454592,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Multi-Reader","fstype":null,"label":null,"mountpoints":[null],
 "children":[
  {"name":"sdh1","path":"/dev/sdh1","size":536870912,"type":"part","rm":true,"ro":false,"tran":null,"model":null,"fstype":"vfat","label":"bootfs","mountpoints":["/run/media/kieran/bootfs"]},
  {"name":"sdh2","path":"/dev/sdh2","size":127324389376,"type":"part","rm":true,"ro":false,"tran":null,"model":null,"fstype":"ext4","label":"rootfs","mountpoints":[null]}]},
{"name":"sdi","path":"/dev/sdi","size":2000000000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Big Stick","fstype":null,"label":null,"mountpoints":[null]},
{"name":"sdj","path":"/dev/sdj","size":32000000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Pool Stick","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"sdj1","path":"/dev/sdj1","size":31000000000,"type":"part","rm":true,"ro":false,"tran":null,"model":null,"fstype":"linux_raid_member","label":null,"mountpoints":[null]}]},
{"name":"sdk","path":"/dev/sdk","size":32000000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Stick","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"sdk1","path":"/dev/sdk1","size":31000000000,"type":"part","rm":true,"ro":false,"tran":null,"model":null,"fstype":"ext4","label":null,"mountpoints":["/mnt/data"]}]},
{"name":"nvme0n1","path":"/dev/nvme0n1","size":4000787030016,"type":"disk","rm":false,"ro":false,"tran":"nvme","model":"Samsung","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"nvme0n1p2","path":"/dev/nvme0n1p2","size":3999761694720,"type":"part","rm":false,"ro":false,"tran":"nvme","model":null,"fstype":"ext4","label":null,"mountpoints":["/"]}]},
{"name":"nvme1n1","path":"/dev/nvme1n1","size":64000000000,"type":"disk","rm":true,"ro":false,"tran":"nvme","model":"Small NVMe","fstype":null,"label":null,"mountpoints":[null]},
{"name":"sdl","path":"/dev/sdl","size":64000000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Rooty","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"sdl1","path":"/dev/sdl1","size":63000000000,"type":"part","rm":true,"ro":false,"tran":null,"model":null,"fstype":"ext4","label":null,"mountpoints":["/"]}]}
]}"#;

fn verdict(path: &str, policy: &Policy) -> Verdict {
    let listing = parse_listing(LISTING).unwrap();
    judge(find_disk(&listing, path).unwrap(), policy)
}

fn reasons(path: &str, policy: &Policy) -> Vec<Reason> {
    match verdict(path, policy) {
        Verdict::Rejected(reasons) => reasons,
        Verdict::Allowed => panic!("{path} was allowed"),
    }
}

#[test]
fn removable_card_of_119_gb_is_allowed() {
    assert!(verdict("/dev/sdh", &Policy::default()).is_allowed());
}

#[test]
fn usb_zfs_disk_is_refused_though_on_usb() {
    let found = reasons("/dev/sda", &Policy::default());
    assert!(found.iter().any(|r| matches!(r, Reason::ZfsPool(_))));
    assert!(found.iter().any(|r| matches!(r, Reason::TooLarge { .. })));
    assert!(found.contains(&Reason::NotRemovable));
}

#[test]
fn zfs_disk_marked_removable_and_small_is_still_refused() {
    let mut listing = parse_listing(LISTING).unwrap();
    let sda = listing.iter_mut().find(|d| d.name == "sda").unwrap();
    sda.rm = true;
    sda.size = Some(100_000_000_000);
    assert!(!judge(sda, &Policy::default()).is_allowed());
}

#[test]
fn zpool_status_member_is_refused_without_fstype() {
    let policy = Policy {
        zpool_members: vec!["/dev/sdh".into()],
        ..Policy::default()
    };
    assert!(
        reasons("/dev/sdh", &policy)
            .iter()
            .any(|r| matches!(r, Reason::ZfsPool(_)))
    );
}

#[test]
fn nvme_disk_is_refused() {
    assert!(reasons("/dev/nvme0n1", &Policy::default()).contains(&Reason::Nvme));
    assert!(reasons("/dev/nvme1n1", &Policy::default()).contains(&Reason::Nvme));
}

#[test]
fn root_disk_is_refused() {
    let found = reasons("/dev/nvme0n1", &Policy::default());
    assert!(found.iter().any(|r| matches!(r, Reason::RootDisk(_))));
    let found = reasons("/dev/sdl", &Policy::default());
    assert!(found.iter().any(|r| matches!(r, Reason::RootDisk(_))));
}

#[test]
fn oversize_removable_disk_is_refused() {
    let found = reasons("/dev/sdi", &Policy::default());
    assert!(found.iter().any(|r| matches!(r, Reason::TooLarge { .. })));
}

#[test]
fn ceiling_is_configurable_but_never_lifts_other_refusals() {
    let policy = Policy {
        ceiling_bytes: u64::MAX,
        ..Policy::default()
    };
    assert!(verdict("/dev/sdi", &policy).is_allowed());
    assert!(!verdict("/dev/sda", &policy).is_allowed());
    assert!(!verdict("/dev/nvme0n1", &policy).is_allowed());
}

#[test]
fn empty_reader_slot_is_refused() {
    assert!(reasons("/dev/sde", &Policy::default()).contains(&Reason::EmptySlot));
}

#[test]
fn raid_member_is_refused() {
    let found = reasons("/dev/sdj", &Policy::default());
    assert!(
        found
            .iter()
            .any(|r| matches!(r, Reason::ArrayOrVolumeMember(_)))
    );
}

#[test]
fn system_mount_is_refused() {
    let found = reasons("/dev/sdk", &Policy::default());
    assert!(found.contains(&Reason::SystemMount("/mnt/data".into())));
}

#[test]
fn only_removable_media_mounts_are_unmounted() {
    let listing = parse_listing(LISTING).unwrap();
    let plan = unmount_plan(find_disk(&listing, "/dev/sdh").unwrap());
    assert_eq!(plan, vec!["/dev/sdh1".to_string()]);
}

#[test]
fn real_lsblk_shape_with_null_mountpoints_parses() {
    let listing = parse_listing(LISTING).unwrap();
    assert_eq!(listing.len(), 9);
}
