//! Tab "Patches": the two things that are set up once, the memory patch and the widescreen fix.

use em4_core::Lang;
use em4_suite::strings::{Key, tr};

use super::memory_tab::{self, MemorySection};
use super::theme::Fonts;
use super::widescreen_tab::WidescreenSection;
use super::widgets::{self, Built};

#[derive(Default)]
pub struct PatchesTab {
    tab: nwg::Tab,
    divider: nwg::Label,
}

impl PatchesTab {
    /// Builds the tab and puts both sections on it, one below the other.
    pub fn build(
        &mut self,
        tabs: &nwg::TabsContainer,
        lang: Lang,
        fonts: &Fonts,
        memory: &mut MemorySection,
        widescreen: &mut WidescreenSection,
    ) -> Built {
        nwg::Tab::builder()
            .text(tr(lang, Key::TabPatches))
            .parent(tabs)
            .build(&mut self.tab)?;
        let top = 10;
        memory.build(&self.tab, lang, fonts, top)?;
        let line = top + memory_tab::HEIGHT + 6;
        widgets::divider(&mut self.divider, &self.tab, (12, line), 696)?;
        widescreen.build(&self.tab, lang, fonts, line + 14)
    }
}
