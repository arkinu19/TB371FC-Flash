use super::*;
use serde_json::json;

fn row(label: &str, file: &str, start: &str, n: u64) -> String {
    format!(
        "  <program SECTOR_SIZE_IN_BYTES=\"4096\" file_sector_offset=\"0\" filename=\"{file}\" label=\"{label}\" num_partition_sectors=\"{n}\" physical_partition_number=\"0\" start_sector=\"{start}\" />\r\n"
    )
}
fn data() -> String {
    row("userdata", "userdata_1.img", "3308072", 2)
        + &row("userdata", "userdata_2.img", "3308584", 8)
        + &row("userdata", "userdata_3.img", "3309094", 53772)
}
fn list(data: &str) -> String {
    let before = row("super", "super_1.img", "8712", 99) + &row("metadata", "metadata.img", "3205672", 4096);
    format!("<?xml version='1.0' ?>\r\n<data>\r\n{before}{data}{}</data>\r\n", row("PrimaryGPT", "gpt_main0.bin", "0", 6))
}
/// A package folder whose first data image starts like the published one.
fn package(text: &str, formatted: bool) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let image = root.path().join("image");
    fs::create_dir(&image).unwrap();
    fs::create_dir(root.path().join("work")).unwrap();
    fs::write(image.join(LIST), text).unwrap();
    let mut head = vec![0; 8192];
    if formatted {
        head[1024..1028].copy_from_slice(&0xF2F5_2010_u32.to_le_bytes());
    }
    fs::write(image.join("userdata_1.img"), head).unwrap();
    root
}
const FULL: [&str; 4] = ["oneui_full", "zui_full", "edl_full", "oneui_r5_full"];
const KEEP: [&str; 9] = [
    "edl_delta", "edl_update", "edl_force49", "kernel_edl", "kernel_su", "stock_kernel", "r9_3_update", "r9_3_delta", "",
];

#[test]
fn a_full_install_clears_the_start_of_the_data_area() {
    let root = package(&list(&data()), true);
    let (image, work) = (root.path().join("image"), root.path().join("work"));
    let before = fs::read(image.join(LIST)).unwrap();
    for kind in FULL {
        let p = json!({"kind": kind});
        prepare(&p, &image, &work).unwrap();
        check(&p, &image, &work).unwrap();
        assert_eq!(fs::read(work.join(ZEROS)).unwrap(), [0; 8192]);
        let sent = fs::read_to_string(work.join(NAME)).unwrap();
        // One entry in the place of the three. Everything else is byte for byte the same.
        let (head, tail) = list("@").split_once('@').map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap();
        let new = sent.strip_prefix(&*head).unwrap().strip_suffix(&*tail).unwrap().trim();
        assert_eq!((guard::value(new, "filename"), guard::value(new, "start_sector")), (Some(ZEROS), Some("3308072")));
        assert_eq!((guard::value(new, "num_partition_sectors"), guard::value(new, "physical_partition_number")), (Some("2"), Some("0")));
        assert_eq!(new.matches('<').count(), 1);
        assert!(!sent.contains("userdata_") && sent.contains("metadata.img"));
    }
    assert_eq!(names("rawprogram0.xml,rawprogram1.xml,patch0.xml", &work), "fresh_rawprogram0.xml,rawprogram1.xml,patch0.xml");
    // The verified package stays as it was.
    assert_eq!(fs::read(image.join(LIST)).unwrap(), before);
    assert_eq!(fs::read_dir(&image).unwrap().count(), 2);
}

#[test]
fn installs_that_keep_the_data_send_the_list_of_the_package() {
    // Even if such a package held a list like that of a full one.
    let root = package(&list(&data()), true);
    let (image, work) = (root.path().join("image"), root.path().join("work"));
    for kind in KEEP {
        let p = json!({"kind": kind});
        assert_ne!(package_category(&p), 0);
        prepare(&p, &image, &work).unwrap();
        check(&p, &image, &work).unwrap();
        assert_eq!(fs::read_dir(&work).unwrap().count(), 0, "{kind}");
        assert_eq!(names("rawprogram0.xml,patch0.xml", &work), "rawprogram0.xml,patch0.xml");
    }
    for name in ["rawprogram_ksu.xml", "rawprogram_r9_3_delta.xml,patch4.xml"] {
        fs::write(work.join(NAME), "").unwrap();
        assert_eq!(names(name, &work), name);
    }
    // A list that should not be there stops the install.
    assert!(check(&json!({"kind": "edl_delta"}), &image, &work).is_err());
}

#[test]
fn a_package_without_a_formatted_data_area_stays_as_it_is() {
    let p = json!({"kind": "edl_full"});
    let named = row("userdata", "", "3308072", 27385299);
    for (text, formatted) in [(list(&data()), false), (list(""), true), (list(&named), true)] {
        let root = package(&text, formatted);
        let (image, work) = (root.path().join("image"), root.path().join("work"));
        prepare(&p, &image, &work).unwrap();
        check(&p, &image, &work).unwrap();
        assert_eq!(fs::read_dir(&work).unwrap().count(), 0);
    }
}

#[test]
fn anything_unclear_or_changed_stops_before_the_transfer() {
    let p = json!({"kind": "edl_full"});
    let stop = |text: &str| {
        let root = package(text, true);
        prepare(&p, &root.path().join("image"), &root.path().join("work")).unwrap_err().to_string()
    };
    let good = list(&data());
    for bad in [
        good.replace("file_sector_offset=\"0\" filename=\"userdata_2", "file_sector_offset=\"8\" filename=\"userdata_2"),
        good.replace("3308584\" />", "3308584\"></program>"),
        good.replace("3308584", "NUM_DISK_SECTORS-5."),
        good.replace(&data(), &format!("<!-- {} -->", data())),
    ] {
        assert!(stop(&bad).starts_with(guard::UNCLEAR), "{bad}");
    }
    // The protected areas are still refused, also by a full install.
    let own = list(&(row("persist", "a.img", "8", 1) + &data()));
    assert!(stop(&own).starts_with(guard::OWN_AREA));

    let root = package(&good, true);
    let (image, work) = (root.path().join("image"), root.path().join("work"));
    prepare(&p, &image, &work).unwrap();
    for (name, bytes) in [(ZEROS, vec![1; 8192]), (ZEROS, vec![0; 4096]), (NAME, good.clone().into_bytes())] {
        let kept = fs::read(work.join(name)).unwrap();
        fs::write(work.join(name), bytes).unwrap();
        assert_eq!(check(&p, &image, &work).unwrap_err().to_string(), CHANGED_FILES);
        fs::write(work.join(name), kept).unwrap();
        check(&p, &image, &work).unwrap();
    }
    // The loader would take a file of the same name from the package.
    fs::write(image.join(ZEROS), "").unwrap();
    assert!(check(&p, &image, &work).is_err());
}

/// The folder that `published.py` makes: one folder per published full package
/// with its lists, `userdata_1.img` and `sizes.json`, the name and size of every
/// file. Runs the bundled loader on the PC only and compares what it would send.
#[test]
#[ignore = "requires TB371FC_QA_FULL and TB371FC_FH_LOADER"]
fn the_real_loader_accepts_every_published_full_package() {
    let all = PathBuf::from(std::env::var_os("TB371FC_QA_FULL").unwrap());
    let tool = PathBuf::from(std::env::var_os("TB371FC_FH_LOADER").unwrap());
    let mut seen = 0;
    for folder in fs::read_dir(all).unwrap() {
        let folder = folder.unwrap().path();
        if !folder.join(LIST).is_file() {
            continue;
        }
        let root = tempfile::tempdir().unwrap();
        let (image, work) = (root.path().join("image"), root.path().join("work"));
        fs::create_dir(&image).unwrap();
        fs::create_dir_all(work.join("tools")).unwrap();
        fs::copy(&tool, work.join("tools/fh_loader.exe")).unwrap();
        // The loader only looks at the length here, so the images are empty files of that size.
        let sizes: Value = serde_json::from_slice(&fs::read(folder.join("sizes.json")).unwrap()).unwrap();
        for (name, size) in sizes.as_object().unwrap() {
            let known = folder.join(name);
            if known.is_file() {
                fs::copy(known, image.join(name)).unwrap();
            } else if !name.is_empty() && !name.ends_with(".elf.txt") {
                let small = name.ends_with(".img") || name.ends_with(".bin") || name.ends_with(".mbn") || name.ends_with(".elf");
                if small {
                    let f = File::create(image.join(name)).unwrap();
                    sparse(&f);
                    f.set_len(size[0].as_u64().unwrap()).unwrap();
                }
            }
        }
        let p = json!({"kind": "edl_full", "model": "TB371FC", "boot_lun": 1});
        let (tx, _rx) = mpsc::channel();
        let run = |fresh: bool| -> Vec<String> {
            if fresh {
                prepare(&p, &image, &work).unwrap();
                check(&p, &image, &work).unwrap();
            }
            check_loader(&p, &work, &tx, &Default::default()).unwrap();
            let text = fs::read(work.join("simulation.log")).unwrap();
            String::from_utf8_lossy(&text)
                .lines()
                .filter(|l| l.contains("In handleProgram(") || l.contains("sectors needed at location"))
                .map(|l| l.split_once("INFO: ").unwrap().1.to_owned())
                .collect()
        };
        let old = run(false);
        let new = run(true);
        let gone: Vec<_> = old.iter().filter(|l| !new.contains(l)).collect();
        let added: Vec<_> = new.iter().filter(|l| !old.contains(l)).collect();
        println!("{folder:?}\n  before {} after {}\n  gone {gone:#?}\n  added {added:#?}", old.len(), new.len());
        assert_eq!(new.len() + 18, old.len());
        assert!(gone.iter().all(|l| l.contains("userdata_") || l.contains("location 33")));
        assert_eq!(added, [&format!("In handleProgram('{ZEROS}')")]);
        assert!(new.iter().any(|l| l.contains("2 sectors needed at location 3308072 on LUN 0")));
        seen += 1;
    }
    assert!(seen >= 5, "{seen}");
}
/// Keeps the empty stand-ins from taking space on the disk.
fn sparse(file: &File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::{Ioctl::FSCTL_SET_SPARSE, IO::DeviceIoControl};
    let mut got = 0;
    let none = std::ptr::null_mut();
    // No buffer is passed, only the handle of the open file.
    let ok = unsafe { DeviceIoControl(file.as_raw_handle(), FSCTL_SET_SPARSE, none, 0, none, 0, &mut got, none.cast()) };
    assert_ne!(ok, 0);
}
