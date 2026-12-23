use std::collections::HashMap;

use ql_core::Instance;

use super::{
    FolderId, SidebarConfig, SidebarFolder, SidebarNode, SidebarNodeKind, SidebarSelection,
};

pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }

    let mut query_chars = query.chars();
    let mut current = query_chars.next()?;
    let mut first_match = None;
    let mut last_match = None;
    let mut score = 0;

    for (i, c) in text.to_lowercase().chars().enumerate() {
        if c != current {
            continue;
        }
        if last_match.is_some_and(|j| j + 1 == i) {
            score += 5;
        } else {
            score += 1;
        }
        if first_match.is_none() {
            first_match = Some(i);
            score += 3;
        }
        last_match = Some(i);

        match query_chars.next() {
            Some(next) => current = next,
            None => return Some(score - first_match.unwrap_or(0) as i32),
        }
    }
    None
}

pub fn node_included(node: &SidebarNode, query: &str) -> bool {
    fuzzy_score(query, &node.name).is_some()
        || match &node.kind {
            SidebarNodeKind::Folder(f) => folder_has_any_match(f, query),
            SidebarNodeKind::Instance(_) => false,
        }
}

pub fn folder_has_any_match(folder: &SidebarFolder, query: &str) -> bool {
    folder
        .children
        .iter()
        .any(|child| node_included(child, query))
}

pub fn folder_has_instance_match(folder: &SidebarFolder, query: &str) -> bool {
    folder.children.iter().any(|child| match &child.kind {
        SidebarNodeKind::Instance(_) => fuzzy_score(query, &child.name).is_some(),
        SidebarNodeKind::Folder(f) => folder_has_instance_match(f, query),
    })
}

pub fn folder_default_expanded_in_search(
    node: &SidebarNode,
    folder: &SidebarFolder,
    query: &str,
) -> bool {
    folder_has_instance_match(folder, query)
        || (fuzzy_score(query, &node.name).is_none() && folder_has_any_match(folder, query))
}

pub fn folder_is_expanded_in_search(
    node: &SidebarNode,
    folder: &SidebarFolder,
    query: &str,
    expanded: &HashMap<FolderId, bool>,
) -> bool {
    expanded
        .get(&folder.id)
        .copied()
        .unwrap_or_else(|| folder_default_expanded_in_search(node, folder, query))
}

impl SidebarConfig {
    pub fn search_count(&self, query: &str) -> usize {
        fn walk(nodes: &[SidebarNode], query: &str) -> usize {
            nodes
                .iter()
                .map(|node| {
                    usize::from(fuzzy_score(query, &node.name).is_some())
                        + match &node.kind {
                            SidebarNodeKind::Instance(_) => 0,
                            SidebarNodeKind::Folder(f) => walk(&f.children, query),
                        }
                })
                .sum()
        }
        if query.trim().is_empty() {
            return 0;
        }
        walk(&self.list, query)
    }

    pub fn search_closest_instance(&self, query: &str) -> Option<Instance> {
        fn walk(nodes: &[SidebarNode], query: &str, best: &mut Option<(i32, Instance)>) {
            for node in nodes {
                match &node.kind {
                    SidebarNodeKind::Instance(kind) => {
                        if let Some(score) = fuzzy_score(query, &node.name)
                            && best.as_ref().is_none_or(|(b, _)| score > *b)
                        {
                            *best = Some((
                                score,
                                Instance {
                                    name: node.name.clone(),
                                    kind: *kind,
                                },
                            ));
                        }
                    }
                    SidebarNodeKind::Folder(f) => walk(&f.children, query, best),
                }
            }
        }

        if query.trim().is_empty() {
            return None;
        }
        let mut best = None;
        walk(&self.list, query, &mut best);
        best.map(|(_, n)| n)
    }

    pub fn search_visible_instances(
        &self,
        query: &str,
        expanded: &HashMap<FolderId, bool>,
    ) -> Vec<Instance> {
        fn walk(
            nodes: &[SidebarNode],
            query: &str,
            expanded: &HashMap<FolderId, bool>,
            include_all: bool,
            out: &mut Vec<Instance>,
        ) {
            for node in nodes {
                match &node.kind {
                    SidebarNodeKind::Instance(kind) => {
                        if include_all || fuzzy_score(query, &node.name).is_some() {
                            out.push(Instance {
                                name: node.name.clone(),
                                kind: *kind,
                            });
                        }
                    }
                    SidebarNodeKind::Folder(folder) => {
                        if !include_all && !node_included(node, query) {
                            continue;
                        }
                        if folder_is_expanded_in_search(node, folder, query, expanded) {
                            let include_all = expanded.get(&folder.id).copied() == Some(true);
                            walk(&folder.children, query, expanded, include_all, out);
                        }
                    }
                }
            }
        }

        let query = query.trim();
        let mut out = Vec::new();
        if !query.is_empty() {
            walk(&self.list, query, expanded, false, &mut out);
        }
        out
    }

    pub fn search_folder_default_expanded(&self, id: FolderId, query: &str) -> bool {
        self.get_node(&SidebarSelection::Folder(id))
            .is_some_and(|node| match &node.kind {
                SidebarNodeKind::Folder(f) => folder_default_expanded_in_search(node, f, query),
                SidebarNodeKind::Instance(_) => false,
            })
    }
}
