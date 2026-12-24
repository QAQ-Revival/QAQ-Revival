//! The components the organization forks release by themselves, `install/component-packages.cjs`.

use super::component_updates::ComponentPackage;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Component {
    XxmiRuntime,
    EfmiCore,
    Efmr,
    XxmiRuntimeVulkan,
    WwmiDx12,
    Eff,
    EndfieldHdr,
}

/// The package of a component, one object for the life of the program.
pub fn component_package(_component: Component) -> &'static dyn ComponentPackage {
    todo!()
}
