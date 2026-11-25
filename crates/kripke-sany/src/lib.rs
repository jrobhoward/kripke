//! Reads SANY's XML export into `kripke-ir`.
//!
//! TLC's parser and semantic analyser, SANY, prints a module and every
//! module it depends on as XML (`java -cp tla2tools.jar
//! tla2sany.xml.XMLExporter Spec.tla`; schema at
//! <https://proofs.tlapl.us/doc/web/sany.xsd>). The export carries full
//! definition bodies, levels and source locations, so it is enough to
//! build the semantic tree without a parser of kripke's own. Java is needed
//! to produce the XML ([`Sany`]), not to read it ([`from_xml`]).
//!
//! Proofs and theorems are skipped, as TLC skips them. Built-in operators
//! kripke does not know, and constructs kripke cannot represent, are
//! errors naming their line in the XML rather than parts quietly left out.

#![forbid(unsafe_code)]

mod convert;
mod error;
mod export;
mod order;
mod xml;

pub use convert::from_xml;
pub use error::SanyError;
pub use export::Sany;
pub use order::{standard_module, tlc_string_order};
