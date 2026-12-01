use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use codex_protocol::ThreadId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum TaskCreationOrigin {
    UserCommand,
    AgentTool,
    #[default]
    Unknown,
}

impl TaskCreationOrigin {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::UserCommand => "User",
            Self::AgentTool => "Agent",
            Self::Unknown => "",
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::UserCommand => "user-command",
            Self::AgentTool => "agent-tool",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskLineageMetadata {
    pub(crate) parent_thread_id: String,
    #[serde(default)]
    pub(crate) created_by: TaskCreationOrigin,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct TaskLineageFile {
    version: u32,
    #[serde(default)]
    tasks: BTreeMap<String, TaskLineageMetadata>,
}

type SharedTaskLineageMap = Arc<Mutex<BTreeMap<String, TaskLineageMetadata>>>;
static SHARED_TASK_LINEAGE_STORES: OnceLock<
    Mutex<HashMap<PathBuf, Weak<Mutex<BTreeMap<String, TaskLineageMetadata>>>>>,
> = OnceLock::new();

#[derive(Clone, Default)]
pub(crate) struct TaskLineageStore {
    path: Option<PathBuf>,
    tasks: SharedTaskLineageMap,
}

impl TaskLineageStore {
    pub(crate) fn new(codex_home: &Path) -> Self {
        let path = codex_home.join("mikodex-task-lineage.json");
        let tasks = shared_tasks(&path);
        Self {
            path: Some(path),
            tasks,
        }
    }

    /// Reload records written by another owner of the same Mikodex home.
    pub(crate) fn refresh(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        *tasks = read_tasks(path);
    }

    pub(crate) fn metadata_for(&self, thread_id: &str) -> Option<TaskLineageMetadata> {
        self.tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(thread_id)
            .cloned()
    }

    pub(crate) fn entries(&self) -> BTreeMap<String, TaskLineageMetadata> {
        self.refresh();
        self.tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn record(
        &self,
        child: ThreadId,
        parent: ThreadId,
        created_by: TaskCreationOrigin,
    ) -> std::io::Result<()> {
        self.refresh();
        if child == parent {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a task cannot be its own parent",
            ));
        }

        let child_id = child.to_string();
        let parent_id = parent.to_string();
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        let mut cursor = parent_id.clone();
        for _ in 0..=tasks.len() {
            if cursor == child_id {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "task parent relation would create a cycle",
                ));
            }
            let Some(next) = tasks
                .get(&cursor)
                .map(|entry| entry.parent_thread_id.clone())
            else {
                break;
            };
            cursor = next;
        }

        tasks.insert(
            child_id,
            TaskLineageMetadata {
                parent_thread_id: parent_id,
                created_by,
            },
        );
        if let Some(path) = &self.path {
            persist(path, &tasks)?;
        }
        Ok(())
    }
}

fn shared_tasks(path: &Path) -> SharedTaskLineageMap {
    let stores = SHARED_TASK_LINEAGE_STORES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut stores = stores.lock().unwrap_or_else(PoisonError::into_inner);
    stores.retain(|_, tasks| tasks.strong_count() > 0);
    if let Some(tasks) = stores.get(path).and_then(Weak::upgrade) {
        return tasks;
    }
    let tasks = Arc::new(Mutex::new(read_tasks(path)));
    stores.insert(path.to_path_buf(), Arc::downgrade(&tasks));
    tasks
}

fn read_tasks(path: &Path) -> BTreeMap<String, TaskLineageMetadata> {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<TaskLineageFile>(&bytes) {
            Ok(file) => file.tasks,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "could not read Mikodex task lineage");
                BTreeMap::new()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not read Mikodex task lineage");
            BTreeMap::new()
        }
    }
}

fn persist(path: &Path, tasks: &BTreeMap<String, TaskLineageMetadata>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&TaskLineageFile {
        version: 1,
        tasks: tasks.clone(),
    })
    .map_err(std::io::Error::other)?;
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    temp.write_all(&bytes)?;
    temp.flush()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn mikodex_task_lineage_persists_parent_and_creation_origin() {
        let home = tempdir().expect("home");
        let child = ThreadId::new();
        let parent = ThreadId::new();
        let grandchild = ThreadId::new();

        let store = TaskLineageStore::new(home.path());
        store
            .record(child, parent, TaskCreationOrigin::UserCommand)
            .expect("record task");
        store
            .record(grandchild, child, TaskCreationOrigin::AgentTool)
            .expect("record nested task");

        let loaded = TaskLineageStore::new(home.path());
        let metadata = loaded
            .metadata_for(&child.to_string())
            .expect("persisted task metadata");
        assert_eq!(metadata.parent_thread_id, parent.to_string());
        assert_eq!(metadata.created_by, TaskCreationOrigin::UserCommand);
        let nested_metadata = loaded
            .metadata_for(&grandchild.to_string())
            .expect("persisted nested task metadata");
        assert_eq!(nested_metadata.parent_thread_id, child.to_string());
        assert_eq!(nested_metadata.created_by, TaskCreationOrigin::AgentTool);
    }

    #[test]
    fn mikodex_task_lineage_rejects_cycles() {
        let store = TaskLineageStore::default();
        let root = ThreadId::new();
        let child = ThreadId::new();
        let grandchild = ThreadId::new();
        store
            .record(child, root, TaskCreationOrigin::AgentTool)
            .expect("child");
        store
            .record(grandchild, child, TaskCreationOrigin::AgentTool)
            .expect("grandchild");

        let error = store
            .record(root, grandchild, TaskCreationOrigin::UserCommand)
            .expect_err("cycle must be rejected");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn mikodex_task_lineage_refreshes_records_from_other_store_instances() {
        let home = tempdir().expect("home");
        let child = ThreadId::new();
        let parent = ThreadId::new();
        let writer = TaskLineageStore::new(home.path());
        let reader = TaskLineageStore::new(home.path());

        writer
            .record(child, parent, TaskCreationOrigin::AgentTool)
            .expect("record task");

        let entries = reader.entries();
        let metadata = entries.get(&child.to_string()).expect("refreshed metadata");
        assert_eq!(metadata.parent_thread_id, parent.to_string());
        assert_eq!(metadata.created_by, TaskCreationOrigin::AgentTool);
    }

    #[test]
    fn mikodex_task_lineage_reads_older_records_without_origin() {
        let home = tempdir().expect("home");
        fs::write(
            home.path().join("mikodex-task-lineage.json"),
            r#"{"version":1,"tasks":{"child":{"parentThreadId":"parent"}}}"#,
        )
        .expect("write legacy record");

        let metadata = TaskLineageStore::new(home.path())
            .metadata_for("child")
            .expect("legacy parent");
        assert_eq!(metadata.parent_thread_id, "parent");
        assert_eq!(metadata.created_by, TaskCreationOrigin::Unknown);
    }
}
