//! Kiosk Mode: your screens and what each one shows (see kiosk_screens_view).
use super::helpers::page_shell;
use adw::prelude::*;
use super::{Page, Win};
use crate::core::i18n::tr;
use std::rc::Rc;

pub struct KioskView {
    nav: adw::NavigationPage,
    screens: Rc<super::kiosk_screens_view::KioskScreens>,
}

impl Page for KioskView {
    fn nav(&self) -> &adw::NavigationPage {
        &self.nav
    }

    fn refresh(self: Rc<Self>) {
        self.screens.refresh();
    }
}

impl KioskView {
    pub fn new(win: Win) -> Rc<dyn Page> {
        let (scrolled, main) = page_shell();
        let nav = adw::NavigationPage::builder().title(tr("Kiosk Mode")).tag("kiosk").child(&scrolled).build();
        let screens = super::kiosk_screens_view::KioskScreens::new(win);
        main.append(&screens.root);
        let me = Rc::new(KioskView { nav, screens });
        let m = me.clone();
        me.nav.connect_map(move |_| m.clone().refresh());
        me
    }
}
