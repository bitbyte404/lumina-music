use lumina_gpui::core::cd::{list_cd_drives, SECTOR_SIZE};

#[test]
fn test_live_cd_drive_and_toc_if_present() {
    let drives = list_cd_drives();
    if let Some(d) = drives.iter().find(|x| x.has_disc) {
        #[cfg(target_os = "windows")]
        {
            use lumina_gpui::core::cd::win;

            let toc = win::read_toc(&d.drive).expect("Should read TOC from inserted Audio CD");
            assert!(!toc.tracks.is_empty());
            assert_eq!(toc.disc_id.len(), 28);

            // Verify reading first 4 raw Red Book PCM sectors from Track 1
            let handle = win::DriveHandle::open(&d.drive).expect("Open drive");
            let mut buf = vec![0u8; 4 * SECTOR_SIZE];
            let bytes = handle
                .read_raw_sectors(toc.tracks[0].start_lba, 4, &mut buf)
                .expect("Read raw CD-DA sectors");
            assert_eq!(bytes, 4 * SECTOR_SIZE);
        }
    }
}
