//! Write fresh Career and Secret Technique drafts outside the approved art tree.

#[path = "career_drafts.rs"]
mod career;
#[path = "title_drafts.rs"]
mod titles;

use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::{
    ART, CAREER, Result,
    image::Image,
    labels::{SECRET, TITLES},
    layout::TitleMetrics,
};

fn draft_directory(path: &Path, protected: &[PathBuf]) -> Result<PathBuf> {
    match path.canonicalize() {
        Ok(path) => {
            if protected.iter().any(|root| inside(&path, root)) {
                return Err(
                    format!("draft output is inside approved art: {}", path.display()).into(),
                );
            }
            Ok(path)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let parent = path.parent().ok_or("draft output has no parent")?;
            let name = path
                .file_name()
                .ok_or("draft output has no directory name")?;
            let path = draft_directory(parent, protected)?.join(name);
            fs::create_dir(&path)?;
            draft_directory(&path, protected)
        }
        Err(error) => Err(error.into()),
    }
}

fn inside(path: &Path, root: &Path) -> bool {
    if cfg!(windows) {
        root.components()
            .zip(path.components())
            .all(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
            && root.components().count() <= path.components().count()
    } else {
        path.starts_with(root)
    }
}

fn save(folder: &Path, atlas: &str, name: &str, wording: &str, image: Image) -> Result<()> {
    let target = folder.join(format!("{name}.png"));
    let temporary = folder.join(format!(".{name}.{}.tmp", std::process::id()));
    // Replace the directory entry so even an existing hard link cannot change the original PNG.
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = image
        .write_png(file)
        .and_then(|()| Ok(fs::rename(&temporary, target)?));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    println!(
        "  draft {atlas}/labels/{name} {}x{}: {wording}",
        image.width, image.height
    );
    Ok(())
}

pub(super) fn write(out: &Path, art: &Path) -> Result<()> {
    let protected = [Path::new(ART).canonicalize()?, art.canonicalize()?];
    let out = draft_directory(&std::path::absolute(out)?, &protected)?;
    let career_dir = draft_directory(&out.join(CAREER).join("labels"), &protected)?;
    let title_dir = draft_directory(&out.join(SECRET).join("labels"), &protected)?;
    let metrics = TitleMetrics::read()?;
    let renderer = titles::Renderer::new(metrics.points)?;
    for (name, wording, image) in career::render()? {
        save(&career_dir, CAREER, name, wording, image)?;
    }
    for &(name, wording) in TITLES {
        let [width, height] = metrics.titles[name].1;
        let image = renderer.render(
            name,
            wording,
            usize::try_from(width)?,
            usize::try_from(height)?,
        )?;
        save(&title_dir, SECRET, name, wording, image)?;
    }
    Ok(())
}
