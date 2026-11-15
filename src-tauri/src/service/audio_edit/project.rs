use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::edit_session::EditSession;
use super::renderer::MAX_WAV_FRAMES;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::model::audio_edit::{AudioSource, EditClip};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct ProjectTrack {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProjectClip {
    #[serde(flatten)]
    pub clip: EditClip,
    pub track_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct ProjectDocument {
    pub tracks: Vec<ProjectTrack>,
    pub clips: Vec<ProjectClip>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaveProject {
    pub id: String,
    pub name: String,
    pub document: ProjectDocument,
    pub sources: Vec<AudioSource>,
    pub autosave: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredProject {
    version: u32,
    sample_rate: u32,
    id: String,
    name: String,
    saved_at: u64,
    document: ProjectDocument,
    // id is the SHA-256 of managed 48 kHz stereo float PCM, never a session ID/path.
    sources: Vec<AudioSource>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub saved_at: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MissingSource {
    pub source_id: String,
    pub asset_id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenProject {
    pub id: String,
    pub name: String,
    pub document: ProjectDocument,
    pub sources: Vec<AudioSource>,
    pub missing: Vec<MissingSource>,
    pub recovered: bool,
    pub warnings: Vec<String>,
}

pub(super) struct ProjectStore {
    root: PathBuf,
    lock: Mutex<()>,
}

fn invalid(message: &'static str) -> AppError {
    AppError::new(ErrorCode::InvalidInput, message)
}
fn io(error: std::io::Error) -> AppError {
    AppError::with_source(
        ErrorCode::FileWrite,
        "工程文件读写失败，请检查磁盘和目录权限",
        error,
    )
}

fn plain(path: &Path, directory: bool) -> AppResult<()> {
    let meta = fs::symlink_metadata(path).map_err(io)?;
    if meta.file_type().is_symlink()
        || meta.is_dir() != directory
        || (!directory && !meta.is_file())
        || fs::canonicalize(path).map_err(io)? != path
    {
        return Err(AppError::new(ErrorCode::UnsafePath, "工程路径不安全"));
    }
    Ok(())
}

fn hash(path: &Path, frames: u64) -> AppResult<String> {
    plain(path, false)?;
    let mut file = File::open(path).map_err(io)?;
    if file.metadata().map_err(io)?.len()
        != frames
            .checked_mul(8)
            .ok_or_else(|| invalid("素材长度无效"))?
    {
        return Err(invalid("工程素材已损坏或不完整"));
    }
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 65536];
    loop {
        let n = file.read(&mut buffer).map_err(io)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn digest_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate(project: &StoredProject) -> AppResult<()> {
    if project.version != 1
        || project.sample_rate != 48000
        || Uuid::parse_str(&project.id).is_err()
        || project.name.trim().is_empty()
        || project.name.len() > 240
        || project.sources.len() > 1000
        || project.document.clips.len() > 10000
        || project.document.tracks.is_empty()
        || project.document.tracks.len() > 1000
    {
        return Err(invalid("工程格式、版本或规模不受支持"));
    }
    let mut sources = HashMap::new();
    for source in &project.sources {
        if !digest_id(&source.id)
            || sources.insert(&source.id, source).is_some()
            || source.frames == 0
            || source.frames > MAX_WAV_FRAMES
            || source.peaks.len() > 2048
            || source
                .peaks
                .iter()
                .any(|p| !p.is_finite() || *p < 0.0 || *p > 1.0)
        {
            return Err(invalid("工程素材信息无效"));
        }
    }
    let tracks: HashSet<_> = project.document.tracks.iter().map(|t| &t.id).collect();
    if tracks.len() != project.document.tracks.len() || tracks.iter().any(|id| id.trim().is_empty())
    {
        return Err(invalid("工程轨道标识无效"));
    }
    let mut ids = HashSet::new();
    for item in &project.document.clips {
        let clip = &item.clip;
        let source = sources
            .get(&clip.source_id)
            .ok_or_else(|| invalid("工程引用了未知素材"))?;
        if !tracks.contains(&item.track_id)
            || clip.id.trim().is_empty()
            || !ids.insert(&clip.id)
            || clip.start_frame >= clip.end_frame
            || clip.end_frame > source.frames
            || !clip.gain.is_finite()
            || !(0.0..=2.0).contains(&clip.gain)
            || clip.fade_in_frames > clip.end_frame - clip.start_frame
            || clip.fade_out_frames > clip.end_frame - clip.start_frame
            || clip
                .offset_frame
                .checked_add(clip.end_frame - clip.start_frame)
                .is_none_or(|end| end > MAX_WAV_FRAMES)
        {
            return Err(invalid("工程片段范围或音量无效"));
        }
    }
    for (i, a) in project.document.clips.iter().enumerate() {
        if project.document.clips[i + 1..].iter().any(|b| {
            a.track_id == b.track_id
                && a.clip.offset_frame < b.clip.offset_frame + b.clip.end_frame - b.clip.start_frame
                && b.clip.offset_frame < a.clip.offset_frame + a.clip.end_frame - a.clip.start_frame
        }) {
            return Err(invalid("工程同轨片段重叠"));
        }
    }
    Ok(())
}

// Write and flush in the destination directory, then atomically replace one slot.
// A crash before persist leaves the previous valid slot intact (including on Windows).
fn atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let parent = path.parent().ok_or_else(|| invalid("工程路径无效"))?;
    plain(parent, true)?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(io)?;
    file.write_all(bytes).map_err(io)?;
    file.as_file().sync_all().map_err(io)?;
    file.persist(path).map_err(|e| io(e.error))?;
    Ok(())
}

impl ProjectStore {
    pub(super) fn new(data: &Path) -> AppResult<Self> {
        let root = fs::canonicalize(data).map_err(io)?.join("projects");
        fs::create_dir_all(&root).map_err(io)?;
        plain(&root, true)?;
        Ok(Self {
            root,
            lock: Mutex::new(()),
        })
    }

    fn directory(&self, id: &str, create: bool) -> AppResult<PathBuf> {
        let id = Uuid::parse_str(id)
            .map_err(|_| invalid("工程标识无效"))?
            .to_string();
        plain(&self.root, true)?;
        let directory = self.root.join(id);
        if create {
            fs::create_dir_all(&directory).map_err(io)?;
        }
        plain(&directory, true)?;
        Ok(directory)
    }

    fn latest(&self, directory: &Path) -> AppResult<(StoredProject, bool, Vec<String>)> {
        let mut valid = Vec::new();
        let mut warnings = Vec::new();
        for slot in ["project.json", "recovery.json", "previous.json"] {
            let path = directory.join(slot);
            if !path.try_exists().map_err(io)? {
                continue;
            }
            let read = || -> AppResult<StoredProject> {
                plain(&path, false)?;
                if fs::metadata(&path).map_err(io)?.len() > 16 * 1024 * 1024 {
                    return Err(invalid("工程文件过大"));
                }
                let project: StoredProject = serde_json::from_slice(&fs::read(&path).map_err(io)?)
                    .map_err(|_| invalid("工程文件已损坏"))?;
                validate(&project)?;
                if directory.file_name().and_then(|n| n.to_str()) != Some(&project.id) {
                    return Err(invalid("工程身份不匹配"));
                }
                Ok(project)
            };
            match read() {
                Ok(project) => valid.push((project, slot != "project.json")),
                Err(_) => warnings.push(format!("{slot} 无效，已保留并尝试其他有效保存。")),
            }
        }
        valid.sort_by(|a, b| b.0.saved_at.cmp(&a.0.saved_at));
        let (project, recovered) = valid
            .into_iter()
            .next()
            .ok_or_else(|| invalid("没有可打开的有效工程保存"))?;
        Ok((project, recovered, warnings))
    }

    pub(super) fn list(&self) -> AppResult<Vec<ProjectSummary>> {
        let _guard = self.lock.lock().map_err(|_| invalid("工程存储繁忙"))?;
        plain(&self.root, true)?;
        let mut projects = Vec::new();
        for entry in fs::read_dir(&self.root).map_err(io)? {
            let entry = entry.map_err(io)?;
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if let Ok(directory) = self.directory(&id, false) {
                if let Ok((p, _, _)) = self.latest(&directory) {
                    projects.push(ProjectSummary {
                        id: p.id,
                        name: p.name,
                        saved_at: p.saved_at,
                    });
                }
            }
        }
        projects.sort_by(|a, b| b.saved_at.cmp(&a.saved_at));
        Ok(projects)
    }

    pub(super) fn save(
        &self,
        session: &EditSession,
        request: SaveProject,
    ) -> AppResult<ProjectSummary> {
        let _guard = self.lock.lock().map_err(|_| invalid("工程存储繁忙"))?;
        let directory = self.directory(&request.id, true)?;
        let assets = directory.join("assets");
        fs::create_dir_all(&assets).map_err(io)?;
        plain(&assets, true)?;
        let mut mapping = HashMap::new();
        let mut sources = Vec::new();
        let mut seen = HashSet::new();
        for source in request.sources {
            let cache = session.acquire_source(&source.id)?;
            if source.frames != cache.frames() {
                return Err(invalid("素材长度不匹配"));
            }
            let id = hash(cache.path(), cache.frames())?;
            if mapping.insert(source.id.clone(), id.clone()).is_some() {
                return Err(invalid("素材标识重复"));
            }
            let path = assets.join(format!("{id}.pcm"));
            if path.try_exists().map_err(io)? {
                if hash(&path, cache.frames())? != id {
                    return Err(invalid("工程托管素材已损坏，请重新定位后保存"));
                }
            } else {
                let mut pending = tempfile::NamedTempFile::new_in(&assets).map_err(io)?;
                std::io::copy(&mut File::open(cache.path()).map_err(io)?, &mut pending)
                    .map_err(io)?;
                pending.as_file().sync_all().map_err(io)?;
                pending.persist(&path).map_err(|e| io(e.error))?;
            }
            if seen.insert(id.clone()) {
                sources.push(AudioSource { id, ..source });
            }
        }
        let mut document = request.document;
        for item in &mut document.clips {
            item.clip.source_id = mapping
                .get(&item.clip.source_id)
                .ok_or_else(|| invalid("工程仍有丢失素材，原保存未覆盖"))?
                .clone();
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| invalid("系统时间无效"))?
            .as_millis() as u64;
        let previous = self.latest(&directory).ok().map(|(p, _, _)| p);
        let saved_at = previous.as_ref().map_or(now, |p| now.max(p.saved_at + 1));
        let id = Uuid::parse_str(&request.id)
            .map_err(|_| invalid("工程标识无效"))?
            .to_string();
        let project = StoredProject {
            version: 1,
            sample_rate: 48000,
            id,
            name: request.name.trim().to_owned(),
            saved_at,
            document,
            sources,
        };
        validate(&project)?;
        let bytes = serde_json::to_vec(&project).map_err(|_| invalid("无法编码工程"))?;
        if let Some(previous) = previous {
            atomic(
                &directory.join("previous.json"),
                &serde_json::to_vec(&previous).map_err(|_| invalid("无法备份工程"))?,
            )?;
        }
        atomic(
            &directory.join(if request.autosave {
                "recovery.json"
            } else {
                "project.json"
            }),
            &bytes,
        )?;
        Ok(ProjectSummary {
            id: project.id,
            name: project.name,
            saved_at,
        })
    }

    pub(super) fn open(&self, session: &EditSession, id: &str) -> AppResult<OpenProject> {
        let _guard = self.lock.lock().map_err(|_| invalid("工程存储繁忙"))?;
        let directory = self.directory(id, false)?;
        let (mut project, recovered, warnings) = self.latest(&directory)?;
        let mut sources = Vec::new();
        let mut missing = Vec::new();
        let mut mapping = HashMap::new();
        for descriptor in &project.sources {
            let path = directory
                .join("assets")
                .join(format!("{}.pcm", descriptor.id));
            let restored = (|| {
                plain(&directory.join("assets"), true)?;
                if hash(&path, descriptor.frames)? != descriptor.id {
                    return Err(invalid("素材内容校验失败"));
                }
                session.restore_cache(&path, descriptor)
            })();
            match restored {
                Ok(source) => {
                    mapping.insert(descriptor.id.clone(), source.id.clone());
                    sources.push(source);
                }
                Err(_) => {
                    let placeholder = format!("missing-{}", descriptor.id);
                    mapping.insert(descriptor.id.clone(), placeholder.clone());
                    missing.push(MissingSource {
                        source_id: placeholder,
                        asset_id: descriptor.id.clone(),
                        name: descriptor.name.clone(),
                    });
                }
            }
        }
        for item in &mut project.document.clips {
            item.clip.source_id = mapping[&item.clip.source_id].clone();
        }
        Ok(OpenProject {
            id: project.id,
            name: project.name,
            document: project.document,
            sources,
            missing,
            recovered,
            warnings,
        })
    }

    pub(super) fn relink(
        &self,
        session: &EditSession,
        id: &str,
        asset_id: &str,
        path: &Path,
    ) -> AppResult<AudioSource> {
        let _guard = self.lock.lock().map_err(|_| invalid("工程存储繁忙"))?;
        let directory = self.directory(id, false)?;
        let (project, _, _) = self.latest(&directory)?;
        let descriptor = project
            .sources
            .iter()
            .find(|s| s.id == asset_id)
            .ok_or_else(|| invalid("工程不包含该素材"))?;
        let pending = session.decode_source(path, descriptor.name.clone())?;
        let source = session.register_source(pending)?;
        let result = (|| {
            let cache = session.acquire_source(&source.id)?;
            if cache.frames() != descriptor.frames
                || hash(cache.path(), cache.frames())? != asset_id
            {
                return Err(invalid("所选文件与原素材内容不一致，未替换工程素材"));
            }
            let assets = directory.join("assets");
            fs::create_dir_all(&assets).map_err(io)?;
            plain(&assets, true)?;
            let mut file = tempfile::NamedTempFile::new_in(&assets).map_err(io)?;
            std::io::copy(&mut File::open(cache.path()).map_err(io)?, &mut file).map_err(io)?;
            file.as_file().sync_all().map_err(io)?;
            file.persist(assets.join(format!("{asset_id}.pcm")))
                .map_err(|e| io(e.error))?;
            Ok(source.clone())
        })();
        if result.is_err() {
            let _ = session.release_source(&source.id);
        }
        result
    }
}

#[cfg(test)]
mod tests;
