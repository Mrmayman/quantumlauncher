use iced::{
    Alignment,
    widget::{self, column, row},
};
use ql_mod_manager::loaders::fabric::{
    self, BackendType, FabricVersionList, FabricVersionListItem,
};

use crate::{
    menu_renderer::{Column, tsubtitle},
    state::Message,
};

pub fn version_picker<'a>(
    list: &'a FabricVersionList,
    backend: BackendType,
    selected: Option<&str>,
    label: Option<&'a str>,
    on_backend: impl Fn(BackendType) -> Message + 'a,
    on_selected: impl Fn(FabricVersionListItem) -> Message + 'a,
) -> Column<'a> {
    match list {
        FabricVersionList::Quilt(l)
        | FabricVersionList::Fabric(l)
        | FabricVersionList::LegacyFabric(l)
        | FabricVersionList::OrnitheMCQuilt(l)
        | FabricVersionList::OrnitheMCFabric(l) => version_list(l, selected, label, on_selected),
        FabricVersionList::Beta173 {
            ornithe_mc,
            babric,
            cursed_legacy,
        } => {
            let list = match backend {
                BackendType::OrnitheMCFabric => ornithe_mc,
                BackendType::Babric => babric,
                BackendType::CursedLegacy => cursed_legacy,
                _ => babric,
            };
            column![
                "Pick an implementation of Fabric for beta 1.7.3:",
                widget::pick_list(
                    [
                        BackendType::Babric,
                        BackendType::OrnitheMCFabric,
                        BackendType::CursedLegacy
                    ],
                    Some(backend),
                    on_backend,
                )
                .text_size(12)
                .padding([4, 8]),
                version_list(list, selected, label, on_selected),
            ]
            .spacing(5)
        }
        FabricVersionList::Both {
            legacy_fabric,
            ornithe_mc,
        } => {
            let list = match backend {
                BackendType::LegacyFabric => legacy_fabric,
                BackendType::OrnitheMCFabric => ornithe_mc,
                _ => legacy_fabric,
            };
            column![
                "Pick an implementation of Fabric:",
                widget::pick_list(
                    [BackendType::LegacyFabric, BackendType::OrnitheMCFabric],
                    Some(backend),
                    on_backend,
                )
                .text_size(12)
                .padding([4, 8]),
                version_list(list, selected, label, on_selected),
            ]
            .spacing(5)
        }
        FabricVersionList::Unsupported => unreachable!(),
    }
}

fn version_list<'a>(
    list: &'a [FabricVersionListItem],
    selected: Option<&str>,
    label: Option<&'a str>,
    on_selected: impl Fn(FabricVersionListItem) -> Message + 'a,
) -> Column<'a> {
    let selected = selected.map(|version| FabricVersionListItem {
        loader: fabric::FabricVersion {
            version: version.to_owned(),
        },
    });
    let is_latest = selected.as_ref().is_some_and(|n| list.first() == Some(n));

    let mut col = column![];
    if let Some(label) = label {
        col = col.push(widget::text(label));
    }
    col.push(
        row![
            widget::pick_list(list, selected, on_selected)
                .text_size(12)
                .padding([4, 8])
        ]
        .push_maybe(is_latest.then(|| {
            widget::text("(latest, recommended)")
                .size(11)
                .style(tsubtitle)
        }))
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .spacing(5)
}
