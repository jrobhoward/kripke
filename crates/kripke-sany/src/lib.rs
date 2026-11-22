//! Reads SANY's XML export into `kripke-ir`.
//!
//! TLC's parser and semantic analyser, SANY, prints a module and every
//! module it depends on as XML (`java -cp tla2tools.jar
//! tla2sany.xml.XMLExporter Spec.tla`; schema at
//! <https://proofs.tlapl.us/doc/web/sany.xsd>). The export carries full
//! definition bodies, levels and source locations, so it is enough to
//! build the semantic tree without a parser of kripke's own. Java is needed
//! to produce the XML, not to read it.
//!
//! Empty until ROADMAP F1.

#![forbid(unsafe_code)]
