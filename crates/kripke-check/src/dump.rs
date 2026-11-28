//! `-dump`: the states the search finds, written to a file as TLC writes
//! them (probed against TLC 2026.02.28): each new state as `State n:` and
//! the state, or with `dot` the state graph in GraphViz's dot language,
//! each state a node and each step generated an edge, in the order TLC
//! finds them.
//!
//! A node is named by the state's fingerprint, as in TLC; kripke's are not
//! TLC's (which are not the same from one TLC run to the next either), so
//! the names differ and the graph is the same. Each level's rank lists its
//! initial states, or the states of it that have a successor, as TLC's
//! does: TLC in its hash set's order, kripke in the order they were found.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

use crate::error::StoreError;
use crate::fingerprint::Fingerprint;

/// What `-dump` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumpOptions {
    /// The file, as given: TLC adds `.dump` to it for the states, `.dot`
    /// for the graph when it does not end so.
    pub path: PathBuf,
    /// The graph rather than the states.
    pub dot: Option<DotOptions>,
}

/// `-dump dot,...`'s choices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DotOptions {
    /// `actionlabels`: each edge labeled with its action's name.
    pub action_labels: bool,
    /// `colorize`: each edge colored by its action, with a legend.
    pub colorize: bool,
}

impl DumpOptions {
    /// The file TLC writes: the path with `.dump` added for the states;
    /// for the graph, `.dot` added unless it ends so.
    #[must_use]
    pub fn file(&self) -> PathBuf {
        let given = self.path.as_os_str().to_owned();
        let mut file = given.clone();
        match self.dot {
            None => file.push(".dump"),
            Some(_) if self.path.extension().is_some_and(|e| e == "dot") => {}
            Some(_) => file.push(".dot"),
        }
        PathBuf::from(file)
    }
}

/// The open dump of a search.
pub(crate) struct Dump {
    out: BufWriter<File>,
    path: PathBuf,
    dot: Option<DotOptions>,
    /// States written (`State n:`).
    states: u64,
    /// Each level's new states, for the graph's ranks.
    ranks: Vec<Vec<i64>>,
    /// The actions' labels (a definition with its arguments), for edges.
    actions: Vec<String>,
    /// The actions' definitions, each once, in order: each one's color and
    /// line of the legend, as TLC colors an action by its definition.
    names: Vec<String>,
    /// Each action's definition, as an index into `names`.
    color_of: Vec<usize>,
    /// The state the last edge came from, ranked with it.
    source: Option<Fingerprint>,
}

/// A node's name: the fingerprint's low 64 bits, signed, as TLC's are.
fn node(fp: Fingerprint) -> i64 {
    // The low bits, as they are: a name, not a number.
    #[allow(clippy::cast_possible_truncation)]
    let low = fp as u64;
    low.cast_signed()
}

/// A state's text as a dot label: backslashes and quotes escaped, lines
/// joined by `\n`.
fn label(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

impl Dump {
    /// Opens the dump `options` asks for, with the actions' names.
    pub(crate) fn open(options: &DumpOptions, actions: Vec<String>) -> Result<Self, StoreError> {
        let path = options.file();
        let mut names: Vec<String> = Vec::new();
        let color_of = actions
            .iter()
            .map(|a| {
                let name = a.split('(').next().unwrap_or(a);
                names.iter().position(|n| n == name).unwrap_or_else(|| {
                    names.push(name.to_owned());
                    names.len() - 1
                })
            })
            .collect();
        let file = File::create(&path).map_err(|e| StoreError::io(&path, &e))?;
        let mut dump = Self {
            out: BufWriter::new(file),
            path,
            dot: options.dot,
            states: 0,
            ranks: Vec::new(),
            actions,
            names,
            color_of,
            source: None,
        };
        if let Some(dot) = dump.dot {
            let mut head =
                String::from("strict digraph DiskGraph {\nnode [shape=box,style=rounded]\n");
            if dot.colorize {
                head.push_str("edge [colorscheme=\"paired12\"]\n");
            }
            head.push_str("nodesep=0.35;\nsubgraph cluster_graph {\ncolor=\"white\";\n");
            dump.write(&head)?;
        }
        Ok(dump)
    }

    fn write(&mut self, text: &str) -> Result<(), StoreError> {
        self.out
            .write_all(text.as_bytes())
            .map_err(|e| StoreError::io(&self.path, &e))
    }

    fn rank(&mut self, level: usize, fp: Fingerprint) {
        if self.ranks.len() <= level {
            self.ranks.resize_with(level + 1, Vec::new);
        }
        self.ranks[level].push(node(fp));
    }

    /// A new initial state, shown as `text`.
    pub(crate) fn initial(&mut self, fp: Fingerprint, text: &str) -> Result<(), StoreError> {
        if self.dot.is_some() {
            self.rank(0, fp);
            let line = format!("{} [label=\"{}\",style = filled]\n", node(fp), label(text));
            return self.write(&line);
        }
        self.state(text)
    }

    fn state(&mut self, text: &str) -> Result<(), StoreError> {
        self.states += 1;
        let entry = format!("State {}:\n{text}\n\n", self.states);
        self.write(&entry)
    }

    /// A step from `from`, of level `level` (from 0), to `to` by action
    /// `action` (its index, when known); `new`, the state shown, when `to`
    /// was not found before.
    pub(crate) fn step(
        &mut self,
        (from, level): (Fingerprint, usize),
        to: Fingerprint,
        action: Option<usize>,
        new: Option<&str>,
    ) -> Result<(), StoreError> {
        let Some(dot) = self.dot else {
            return new.map_or(Ok(()), |text| self.state(text));
        };
        // The state's first edge ranks it, unless an initial state, ranked
        // when found.
        if self.source != Some(from) {
            self.source = Some(from);
            if level > 0 {
                self.rank(level, from);
            }
        }
        let name = action
            .filter(|_| dot.action_labels)
            .and_then(|a| self.actions.get(a))
            .map_or("", String::as_str);
        let color = match (dot.colorize, action.and_then(|a| self.color_of.get(a))) {
            (true, Some(c)) => (c + 2).to_string(),
            _ => "black".to_owned(),
        };
        let mut line = format!(
            "{} -> {} [label=\"{}\",color=\"{color}\",fontcolor=\"{color}\"];\n",
            node(from),
            node(to),
            label(name),
        );
        if let Some(text) = new {
            let shown = label(text);
            line.push_str(&format!(
                "{} [label=\"{shown}\",tooltip=\"{shown}\"];\n",
                node(to)
            ));
        }
        self.write(&line)
    }

    /// The graph's ranks and end, and the legend with `colorize`; the file
    /// flushed.
    pub(crate) fn finish(mut self) -> Result<(), StoreError> {
        if let Some(dot) = self.dot {
            let mut tail = String::new();
            for rank in &self.ranks {
                tail.push_str("{rank = same; ");
                for n in rank {
                    tail.push_str(&format!("{n};"));
                }
                tail.push_str("}\n");
            }
            tail.push_str("}\n");
            // A legend of the actions' definitions when there are several.
            if dot.colorize && self.names.len() > 1 {
                tail.push_str(
                    "subgraph cluster_legend {graph[style=bold];label = \"Next State Actions\" style=\"solid\"\nnode [ labeljust=\"l\",colorscheme=\"paired12\",style=filled,shape=record ]\n",
                );
                for (i, name) in self.names.iter().enumerate() {
                    let name = label(name);
                    tail.push_str(&format!("{name} [label=\"{name}\",fillcolor={}]\n", i + 2));
                }
                tail.push('}');
            }
            tail.push('}');
            self.write(&tail)?;
        }
        let path = self.path.clone();
        self.out.flush().map_err(|e| StoreError::io(&path, &e))
    }
}

#[cfg(test)]
#[path = "dump_tests.rs"]
mod dump_tests;
