# Contributing

Kripke is maintained by one person, with no plan to widen its scope. What helps most is a specification that TLC checks and kripke does not: one it refuses, crashes on, or answers differently. The issue forms ask for what is needed to reproduce it.

For a change to the code:

- **Read [CLAUDE.md](CLAUDE.md) first.** It has the layout, the conventions and the Definition of Done, for people and agents alike. [docs/DESIGN.md](docs/DESIGN.md) says why things are as they are, and [docs/ROADMAP.md](docs/ROADMAP.md) what is open.
- **One command checks a change:** `scripts/check.sh`, which CI runs too (`--quick` while working).
- **TLC decides what is right.** A change to what kripke checks comes with its comparison against TLC: which models, and any difference with its cause ([docs/REFERENCES.md](docs/REFERENCES.md)).
- **No copyleft code, read or copied.** The project is MIT OR Apache-2.0; REFERENCES.md lists which other checkers may be read.
- **`CHANGELOG.md` gets a line** for anything a user would notice.

A larger feature is better discussed in an issue before it is written.
