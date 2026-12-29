//! Review the complete dependency closure before the first owner mutation.
use super::{Catalog, CatalogKind, Entry, Staged, Store, sha256};
use nuo_protocol::{
    BundleReceipt, BundleRequest, ControlRequest, PluginActionReport, PluginAdmission,
    PluginInventory, SkillInstallTarget, SkillPackagePlan, SkillPackageRequest,
};
use serde::{Serialize, de::DeserializeOwned};

const CHANGED: &str = "Package state changed. Refresh the catalog and review again.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Installed {
    pub kind: CatalogKind,
    pub id: String,
    pub version: String,
    pub digest: Option<String>,
    pub admission: PluginAdmission,
    pub member: bool,
}

impl Installed {
    pub fn trusted(entry: &Entry) -> Self {
        Self {
            kind: entry.kind,
            id: entry.id.clone(),
            version: entry.version.clone(),
            digest: Some(entry.digest.clone()),
            admission: PluginAdmission::Trusted,
            member: false,
        }
    }
}

pub fn inventory(plugins: &PluginInventory) -> Vec<Installed> {
    plugins
        .entries
        .iter()
        .map(|p| Installed {
            kind: p.kind.into(),
            id: p.id.clone(),
            version: p.version.clone().unwrap_or_default(),
            digest: p.digest.clone(),
            admission: p.admission,
            member: p.origin.is_some(),
        })
        .chain(plugins.bundles.iter().map(|r| Installed {
            kind: CatalogKind::Workflow,
            id: r.manifest.id.clone(),
            version: r.manifest.version.clone(),
            digest: Some(r.digest.clone()),
            admission: PluginAdmission::NotRequired,
            member: r.manifest.origin.is_some(),
        }))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub entry: Entry,
    pub before: Option<Installed>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Install,
    Update,
    Approve,
    Keep,
}

impl Package {
    pub fn current(entry: &Entry, installed: &[Installed]) -> Option<Installed> {
        installed
            .iter()
            // Multiple immutable revisions may coexist, even at one version.
            .find(|p| {
                p.id == entry.id
                    && p.kind == entry.kind
                    && (entry.kind != CatalogKind::Workflow
                        || (!p.member
                            && p.digest.as_ref() == Some(&entry.digest)
                            && p.version == entry.version))
            })
            .cloned()
    }

    pub fn change(&self) -> Result<Change, String> {
        let Some(old) = &self.before else {
            return Ok(Change::Install);
        };
        if self.entry.kind == CatalogKind::Skill {
            if old.admission == PluginAdmission::Invalid {
                return Err("Local changes".into());
            }
            return Ok(if old.digest.as_ref() == Some(&self.entry.digest) {
                Change::Keep
            } else {
                Change::Update
            });
        }
        if self.entry.kind == CatalogKind::Workflow {
            return if Self::current(&self.entry, std::slice::from_ref(old)).is_some() {
                Ok(Change::Keep)
            } else {
                Err("Refresh the catalog".into())
            };
        }
        if old.member
            || matches!(
                old.admission,
                PluginAdmission::Revoked | PluginAdmission::Invalid | PluginAdmission::Expired
            )
        {
            return Err("Manage in Server".into());
        }
        let Some(digest) = &old.digest else {
            return Err("Missing digest".into());
        };
        if digest == &self.entry.digest {
            return match old.admission {
                PluginAdmission::Trusted | PluginAdmission::NotRequired => Ok(Change::Keep),
                PluginAdmission::Pending | PluginAdmission::DigestChanged => Ok(Change::Approve),
                _ => Err("Manage in Server".into()),
            };
        }
        let newer = semver::Version::parse(&self.entry.version)
            .ok()
            .zip(semver::Version::parse(&old.version).ok())
            .is_some_and(|(new, old)| new.cmp_precedence(&old).is_gt());
        if newer {
            Ok(Change::Update)
        } else {
            Err("Version conflict".into())
        }
    }
}

pub fn verify(
    inv: &PluginInventory,
    entry: &Entry,
    approved: bool,
) -> Result<PluginAdmission, String> {
    let row = inv
        .entries
        .iter()
        .find(|p| Some(p.kind) == entry.kind.plugin() && p.id == entry.id)
        .ok_or(CHANGED)?;
    if (row.kind == nuo_protocol::PluginKind::Provider && row.reload_pending)
        || row.origin.is_some()
        || row.digest.as_deref() != Some(entry.digest.as_str())
        || row.version.as_deref() != Some(entry.version.as_str())
    {
        return Err(CHANGED.into());
    }
    match row.admission {
        PluginAdmission::NotRequired | PluginAdmission::Trusted => Ok(row.admission),
        PluginAdmission::Pending | PluginAdmission::DigestChanged if !approved => Ok(row.admission),
        _ => Err(format!(
            "{} is not approved. Check the Server plugins panel.",
            entry.name
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub root: String,
    pub target: SkillInstallTarget,
    pub catalog_digest: String,
    pub items: Vec<Item>,
    pub expected_plan: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: String,
    pub kind: CatalogKind,
    pub publisher: String,
    pub version: String,
    pub digest: String,
    pub endpoint: String,
    pub permissions: Vec<String>,
    pub exports: Vec<String>,
    pub files: Vec<String>,
    pub change: Change,
    pub before: Option<Installed>,
    pub skill: Option<SkillPackagePlan>,
}

fn decode<T: DeserializeOwned>(text: String) -> Result<T, String> {
    serde_json::from_str(&text).map_err(|e| format!("Invalid package response: {e}"))
}

fn source(stage: &Staged) -> Result<String, String> {
    Ok(stage
        .path()
        .to_str()
        .ok_or("Invalid staging directory")?
        .to_owned())
}

pub async fn portable_inventory<F: Future<Output = Result<String, String>>>(
    target: SkillInstallTarget,
    send: impl Fn(ControlRequest) -> F,
) -> Result<Vec<Installed>, String> {
    let skills: Vec<SkillPackagePlan> = decode(
        send(ControlRequest::ManageSkillPackage {
            request: SkillPackageRequest::List { target },
        })
        .await?,
    )?;
    let bundles: Vec<BundleReceipt> = decode(
        send(ControlRequest::ManageBundle {
            request: BundleRequest::List,
        })
        .await?,
    )?;
    Ok(skills
        .into_iter()
        .map(|skill| Installed {
            kind: CatalogKind::Skill,
            id: skill.name,
            version: String::new(),
            digest: Some(skill.digest),
            admission: if skill.modified {
                PluginAdmission::Invalid
            } else {
                PluginAdmission::NotRequired
            },
            member: false,
        })
        .chain(bundles.into_iter().map(|b| Installed {
            kind: CatalogKind::Bundle,
            id: b.id,
            version: b.version,
            digest: Some(b.digest),
            admission: PluginAdmission::NotRequired,
            member: false,
        }))
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallPhase {
    Preparing,
    Installing,
    Verifying,
}

pub async fn preview<F: Future<Output = Result<String, String>>>(
    store: &Store,
    catalog: &Catalog,
    root: &str,
    target: SkillInstallTarget,
    send: impl Fn(ControlRequest) -> F,
) -> Result<Plan, String> {
    Ok(
        prepare(store, catalog, root, target, false, send, |_, _| async {})
            .await?
            .0,
    )
}

async fn prepare<F: Future<Output = Result<String, String>>, P: Future<Output = ()>>(
    store: &Store,
    catalog: &Catalog,
    root: &str,
    target: SkillInstallTarget,
    stage_native: bool,
    send: impl Fn(ControlRequest) -> F,
    progress: impl Fn(InstallPhase, usize) -> P,
) -> Result<(Plan, Vec<Option<Staged>>), String> {
    let entries = catalog.resolve(root)?;
    let mut installed = inventory(&decode(send(ControlRequest::QueryPluginInventory).await?)?);
    if entries
        .iter()
        .any(|e| matches!(e.kind, CatalogKind::Skill | CatalogKind::Bundle))
    {
        installed.extend(portable_inventory(target.clone(), &send).await?);
    } else if target != SkillInstallTarget::User {
        return Err("Choose a skill scope only when installing a skill.".into());
    }
    let mut staged = vec![];
    let mut items = vec![];
    for e in entries {
        progress(InstallPhase::Preparing, items.len()).await;
        let package = Package {
            entry: e.clone(),
            before: Package::current(e, &installed),
        };
        let change = package.change().map_err(|err| format!("{}: {err}", e.id))?;
        let stage = if matches!(e.kind, CatalogKind::Skill | CatalogKind::Bundle)
            || stage_native && matches!(change, Change::Install | Change::Update)
        {
            Some(store.stage(e).await?)
        } else {
            None
        };
        let skill = if e.kind == CatalogKind::Skill {
            let request = SkillPackageRequest::Preview {
                source: source(stage.as_ref().ok_or(CHANGED)?)?,
                target: target.clone(),
            };
            let details: SkillPackagePlan =
                decode(send(ControlRequest::ManageSkillPackage { request }).await?)?;
            if details.name != e.id
                || details.digest != e.digest
                || details.target != target
                || details.modified
                || details.previous_digest != package.before.as_ref().and_then(|p| p.digest.clone())
                || details.files
                    != e.files
                        .iter()
                        .map(|f| (f.path.clone(), f.sha256.clone()))
                        .collect()
            {
                return Err(CHANGED.into());
            }
            Some(details)
        } else {
            None
        };
        items.push(Item {
            id: e.id.clone(),
            kind: e.kind,
            publisher: e.publisher.clone(),
            version: e.version.clone(),
            digest: e.digest.clone(),
            permissions: e.permissions.clone(),
            exports: e.exports.clone(),
            endpoint: e.endpoint.clone(),
            files: e.files.iter().map(|f| f.path.clone()).collect(),
            change,
            before: package.before,
            skill,
        });
        staged.push(stage);
    }
    let mut plan = Plan {
        root: root.into(),
        target,
        catalog_digest: catalog.index_digest.clone(),
        items,
        expected_plan: String::new(),
    };
    plan.expected_plan = sha256(&serde_json::to_vec(&plan).map_err(|e| e.to_string())?);
    Ok((plan, staged))
}

/// Each native mutation is conditional on the reviewed state. Keep already
/// completed independent dependencies on failure. A retry reviews only what
/// remains. A bundle receipt is written last and never confers admission.
pub async fn apply<F: Future<Output = Result<String, String>>>(
    store: &Store,
    plan: &Plan,
    expected_plan: &str,
    send: impl Fn(ControlRequest) -> F,
) -> Result<(), String> {
    apply_with_progress(store, plan, expected_plan, send, |_, _| async {}).await
}

pub async fn apply_with_progress<
    F: Future<Output = Result<String, String>>,
    P: Future<Output = ()>,
>(
    store: &Store,
    plan: &Plan,
    expected_plan: &str,
    send: impl Fn(ControlRequest) -> F,
    progress: impl Fn(InstallPhase, usize) -> P,
) -> Result<(), String> {
    if plan.expected_plan != expected_plan {
        return Err(CHANGED.into());
    }
    let catalog = store.load(false).await?;
    if catalog.index_digest != plan.catalog_digest {
        return Err(CHANGED.into());
    }
    let (checked, staged) = prepare(
        store,
        &catalog,
        &plan.root,
        plan.target.clone(),
        true,
        &send,
        &progress,
    )
    .await?;
    if checked != *plan {
        return Err(CHANGED.into());
    }
    for (index, ((item, stage), entry)) in plan
        .items
        .iter()
        .zip(staged)
        .zip(catalog.resolve(&plan.root)?)
        .enumerate()
    {
        progress(
            if item.change == Change::Keep {
                InstallPhase::Verifying
            } else {
                InstallPhase::Installing
            },
            index,
        )
        .await;
        if item.change == Change::Keep && item.kind != CatalogKind::Bundle {
            continue;
        }
        let result = apply_item(item, stage.as_ref(), entry, &plan.items[..index], &send).await;
        if let Err(error) = result {
            return Err(format!(
                "{}: {error} Refresh before retrying. Completed packages remain installed.",
                item.id
            ));
        }
    }
    Ok(())
}

async fn apply_item<F: Future<Output = Result<String, String>>>(
    item: &Item,
    stage: Option<&Staged>,
    entry: &Entry,
    members: &[Item],
    send: impl Fn(ControlRequest) -> F,
) -> Result<(), String> {
    let previous_digest = item.before.as_ref().and_then(|old| old.digest.clone());
    match item.kind {
        CatalogKind::Skill => {
            let skill = item.skill.as_ref().ok_or(CHANGED)?;
            let request = SkillPackageRequest::Install {
                source: source(stage.ok_or(CHANGED)?)?,
                target: skill.target.clone(),
                expected_plan: skill.expected_plan.clone(),
            };
            let result: SkillPackagePlan =
                decode(send(ControlRequest::ManageSkillPackage { request }).await?)?;
            if result.digest != item.digest || result.name != item.id {
                return Err(CHANGED.into());
            }
        }
        CatalogKind::Bundle => {
            let receipt = BundleReceipt {
                id: item.id.clone(),
                version: item.version.clone(),
                digest: item.digest.clone(),
                members: members
                    .iter()
                    .map(|m| (m.id.clone(), m.digest.clone()))
                    .collect(),
            };
            receipt.validate()?;
            let request = BundleRequest::Record {
                receipt: receipt.clone(),
                previous_digest,
            };
            let result: BundleReceipt =
                decode(send(ControlRequest::ManageBundle { request }).await?)?;
            if result != receipt {
                return Err(CHANGED.into());
            }
        }
        CatalogKind::Workflow => {
            let report: PluginActionReport = decode(
                send(ControlRequest::InstallPlugin {
                    source: source(stage.ok_or(CHANGED)?)?,
                    force: false,
                })
                .await?,
            )?;
            if Package::current(entry, &inventory(&report.inventory)).is_none() {
                return Err(CHANGED.into());
            }
        }
        _ => {
            let report: PluginActionReport = decode(
                send(ControlRequest::ApplyReviewedPlugin {
                    kind: item.kind.plugin().ok_or(CHANGED)?,
                    id: item.id.clone(),
                    digest: item.digest.clone(),
                    source: stage.map(source).transpose()?,
                    previous_digest,
                    previous_admission: item.before.as_ref().map(|old| old.admission),
                })
                .await?,
            )?;
            verify(&report.inventory, entry, true)?;
        }
    }
    Ok(())
}
