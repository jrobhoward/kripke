//! Typed indices into a [`crate::Spec`]'s tables.

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u32);

        impl $name {
            /// The id of the entry at `index` in its table. An index past
            /// `u32::MAX` saturates; no specification comes near it.
            #[must_use]
            pub fn new(index: usize) -> Self {
                Self(u32::try_from(index).unwrap_or(u32::MAX))
            }

            /// The entry's position in its table.
            #[must_use]
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id!(
    /// A module of a [`crate::Spec`].
    ModuleId
);
id!(
    /// An operator definition (`Op(a, b) == e`) of a [`crate::Spec`].
    DefId
);
id!(
    /// A `CONSTANT` or `VARIABLE` declaration of a [`crate::Spec`].
    DeclId
);
id!(
    /// A formal parameter of a definition, or a bound variable of a
    /// quantifier, set constructor, function or `CHOOSE`.
    ParamId
);
id!(
    /// A distinct string literal of a [`crate::Spec`]: each text once,
    /// however many times it is written.
    StrId
);
