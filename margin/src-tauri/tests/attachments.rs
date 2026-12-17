use margin_core::attachments::{image_mime, read_image, read_local_image, MAX_IMAGE_BYTES};
use std::{fs, path::Path};

fn setup() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("attachments");
    fs::create_dir_all(root.join("thread").join("id")).unwrap();
    (dir, root)
}

#[test]
fn reads_an_image_inside_the_attachments_folder() {
    let (_dir, root) = setup();
    let file = root.join("thread/id/shot.PNG");
    fs::write(&file, b"png bytes").unwrap();
    let (bytes, mime) = read_image(&root, &file).unwrap();
    assert_eq!(bytes, b"png bytes");
    assert_eq!(mime, "image/png");
}

#[test]
fn knows_the_image_types_it_shows() {
    assert_eq!(image_mime(Path::new("a.jpg")), Some("image/jpeg"));
    assert_eq!(image_mime(Path::new("a.JPEG")), Some("image/jpeg"));
    assert_eq!(image_mime(Path::new("a.gif")), Some("image/gif"));
    assert_eq!(image_mime(Path::new("a.webp")), Some("image/webp"));
    assert_eq!(image_mime(Path::new("a.svg")), Some("image/svg+xml"));
    assert_eq!(image_mime(Path::new("a.txt")), None);
    assert_eq!(image_mime(Path::new("png")), None);
}

#[test]
fn rejects_paths_that_climb_out_of_the_attachments_folder() {
    let (dir, root) = setup();
    let secret = dir.path().join("secret.png");
    fs::write(&secret, b"secret").unwrap();
    let climbing = root.join("thread/id/../../../secret.png");
    assert!(climbing.exists());
    assert_eq!(
        read_image(&root, &climbing).unwrap_err(),
        "Only attachments can be read."
    );
    assert!(read_image(&root, &secret).is_err());
}

#[test]
fn rejects_a_sibling_folder_sharing_the_prefix() {
    let (dir, root) = setup();
    let sibling = dir.path().join("attachments-other");
    fs::create_dir_all(&sibling).unwrap();
    fs::write(sibling.join("a.png"), b"x").unwrap();
    assert!(read_image(&root, &sibling.join("a.png")).is_err());
}

#[cfg(unix)]
#[test]
fn rejects_symlinks_pointing_outside() {
    let (dir, root) = setup();
    let secret = dir.path().join("secret.png");
    fs::write(&secret, b"secret").unwrap();
    let link = root.join("thread/id/link.png");
    std::os::unix::fs::symlink(&secret, &link).unwrap();
    assert!(read_image(&root, &link).is_err());
}

#[test]
fn rejects_non_images_folders_and_missing_files() {
    let (_dir, root) = setup();
    let text = root.join("thread/id/notes.txt");
    fs::write(&text, b"hello").unwrap();
    assert_eq!(
        read_image(&root, &text).unwrap_err(),
        "The file is not an image."
    );
    let folder = root.join("thread/id/folder.png");
    fs::create_dir_all(&folder).unwrap();
    assert!(read_image(&root, &folder).is_err());
    assert_eq!(
        read_image(&root, &root.join("thread/id/gone.png")).unwrap_err(),
        "The image is missing."
    );
    assert!(read_image(&root, &root).is_err());
}

#[test]
fn rejects_images_over_the_size_limit() {
    let (_dir, root) = setup();
    let file = root.join("thread/id/huge.png");
    let handle = fs::File::create(&file).unwrap();
    handle.set_len(MAX_IMAGE_BYTES + 1).unwrap();
    assert!(read_image(&root, &file).unwrap_err().contains("20 MB"));
}

#[test]
fn a_missing_attachments_folder_reads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("attachments");
    assert!(read_image(&root, &root.join("a.png")).is_err());
}

#[test]
fn local_images_read_from_anywhere_but_only_image_files() {
    let dir = tempfile::tempdir().unwrap();
    let shot = dir.path().join("shot.png");
    fs::write(&shot, b"png bytes").unwrap();
    assert_eq!(
        read_local_image(&shot).unwrap(),
        (b"png bytes".to_vec(), "image/png")
    );

    let secret = dir.path().join("id_rsa");
    fs::write(&secret, b"secret").unwrap();
    assert!(read_local_image(&secret).is_err());
    // A link named like an image is judged by the file it points to.
    #[cfg(unix)]
    {
        let disguised = dir.path().join("disguised.png");
        std::os::unix::fs::symlink(&secret, &disguised).unwrap();
        assert_eq!(
            read_local_image(&disguised).unwrap_err(),
            "The file is not an image."
        );
    }
    assert!(read_local_image(Path::new("shot.png")).is_err());
    assert!(read_local_image(&dir.path().join("gone.png")).is_err());
}
