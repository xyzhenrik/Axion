//! The browser's side of Axion's own pages (`crate::internal`): opening them (Shift+Esc,
//! `chrome://` addresses), keeping the data they pull current, and doing what their buttons
//! ask for.
//!
//! A page asks for data with a `load` message (which also is its timer: the task manager asks
//! every refresh interval); the browser then publishes fresh data to the [`internal::Hub`] and
//! tells the page to pull it ([`REFRESH_SCRIPT`]).

use super::*;
use crate::internal::chrome_urls::{self, SettingsPage, Target};
use crate::internal::{
    self, Page, Theme, about, bookmark_manager as bookmarks, extensions_page as extension_pages,
    flags as flag_pages, shortcuts, task_manager as tasks,
};

/// Run in an open page to make it pull its data again (carries none itself).
const REFRESH_SCRIPT: &str = "window.axionPage && window.axionPage.refresh && window.axionPage.refresh()";

/// The pretty name of the operating system from the text of `/etc/os-release`.
fn os_name(os_release: &str) -> Option<String> {
    os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim().trim_matches('"').to_owned())
        .filter(|v| !v.is_empty())
}

impl Browser {
    /// Shows one of Axion's pages: the tab that has it, or a new tab.
    pub(super) fn open_internal_page(&mut self, page: Page) {
        if self.private_mode && !page.private_allowed() {
            return;
        }
        self.sync_internal_theme();
        self.publish_internal(page);
        let existing = self
            .tabs
            .all()
            .iter()
            .position(|t| internal::page_of_url(&t.url) == Some(page) && t.private == self.private_mode);
        match existing {
            Some(index) => self.select_tab(index),
            None => {
                if let Err(e) = self.open_tab(&page.url(), true) {
                    tracing::error!("opening {} failed: {e:#}", page.host());
                }
            }
        }
    }

    /// What the address field's text means when it is a `chrome://` or `about:` address:
    /// Axion's own page, a setting, a list, or one of Chromium's diagnostic pages. Returns
    /// whether it was handled (otherwise the text is navigated to as usual).
    pub(super) fn open_chrome_url(&mut self, text: &str) -> bool {
        let target = chrome_urls::map(text, &self.config.internal);
        if target == Target::Unchanged {
            return false;
        }
        if let Target::Page(page) = &target
            && self.private_mode
            && !page.private_allowed()
        {
            self.finish_address_edit();
            return true;
        }
        match target {
            Target::Unchanged => return false,
            Target::Page(page) => {
                self.sync_internal_theme();
                self.publish_internal(page);
                self.navigate_to(page.url());
            }
            Target::Chromium(url) => self.navigate_to(url),
            Target::NewTab => {
                let home = self.config.general.effective_homepage().to_owned();
                self.navigate_to(home);
            }
            Target::History => {
                self.finish_address_edit();
                self.run(Action::ShowHistory);
            }
            Target::Downloads => {
                self.finish_address_edit();
                self.show_all_downloads();
            }
            Target::Settings(page) => {
                self.finish_address_edit();
                self.open_settings_page(match page {
                    SettingsPage::Account => Category::Account,
                    SettingsPage::General => Category::General,
                    SettingsPage::Appearance => Category::Appearance,
                    SettingsPage::Tabs => Category::Tabs,
                    SettingsPage::Privacy => Category::Privacy,
                    SettingsPage::Data => Category::Data,
                    SettingsPage::Passwords => Category::Passwords,
                    SettingsPage::Hardware => Category::Hardware,
                    SettingsPage::About => Category::About,
                });
            }
        }
        true
    }

    /// The address of Axion's page (or Chromium's diagnostic page) a `chrome://` address stands
    /// for, for links and the command line; `None` for every other address (and for the
    /// ones that open a setting or a list, which only the address field can do).
    pub(super) fn mapped_chrome_url(&self, url: &str) -> Option<String> {
        match chrome_urls::map(url, &self.config.internal) {
            Target::Page(page) if !(self.private_mode && !page.private_allowed()) => Some(page.url()),
            Target::Chromium(url) => Some(url),
            Target::NewTab => Some(self.config.general.effective_homepage().to_owned()),
            _ => None,
        }
    }

    fn finish_address_edit(&mut self) {
        self.end_address_editing();
        self.end_address_editing();
    }

    /// How the pages look now (accent, language).
    fn sync_internal_theme(&mut self) {
        let current = axion_i18n::language();
        let language = axion_i18n::LANGUAGES.iter().find(|i| i.language == current).map_or("en", |i| i.code);
        self.internal.borrow().hub.set_theme(Theme {
            accent: self.config.appearance.accent.to_string(),
            language: language.to_owned(),
        });
    }

    /// The page's data, as the page pulls it.
    fn internal_data(&mut self, page: Page) -> Option<String> {
        Some(match page {
            Page::Tasks => {
                self.internal.borrow().processes.request();
                self.internal.borrow().processes.set_interval(Duration::from_millis(u64::from(
                    self.config.internal.refresh_interval_ms(),
                )));
                let processes = self.internal.borrow().processes.latest();
                let tabs: Vec<tasks::TabRow> = self
                    .tabs
                    .all()
                    .iter()
                    .chain(self.parked.all())
                    .map(|t| tasks::TabRow {
                        view: t.view,
                        title: t.title.clone(),
                        url: t.url.clone(),
                        private: t.private,
                        lifecycle: t.lifecycle,
                        playing_media: t.playing_media,
                        marker: self.engine.process_marker(t.view),
                    })
                    .collect();
                tasks::data_json(
                    &processes,
                    &tabs,
                    self.memory.used(),
                    &self.config.internal,
                    self.session_notice().as_deref(),
                )
            }
            Page::Bookmarks => {
                let all = self.store.as_ref()?.bookmarks().ok()?;
                bookmarks::data_json(&all)
            }
            Page::Flags => {
                flag_pages::data_json(&self.config.internal, &self.internal.borrow().started_flags)
            }
            Page::Extensions => extension_pages::data_json(
                self.extensions.borrow().views(),
                &extension_pages::Status {
                    enabled: self.config.extensions.enabled,
                    needs_restart: self.extensions.borrow().needs_restart(),
                    installing: self.extensions.borrow().is_installing(),
                    checking: self.extensions.borrow().is_checking(),
                    has_store_extensions: self.extensions.borrow().has_store_extensions(),
                    web_store: self.config.extensions.web_store,
                },
            ),
            Page::Shortcuts => {
                let extensions: Vec<_> = self
                    .extensions
                    .borrow()
                    .views()
                    .iter()
                    .filter(|e| e.enabled && !e.broken)
                    .map(|e| (e.name.clone(), extension_pages::commands_of(&e.dir)))
                    .collect();
                shortcuts::data_json(&shortcuts::groups(&self.keymap, &extensions))
            }
            Page::About => about::about_json(&about::AboutInfo {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                engine: format!("Chromium (CEF {})", axion_engine::cef::cef_version()),
                os: std::fs::read_to_string("/etc/os-release")
                    .ok()
                    .and_then(|t| os_name(&t))
                    .unwrap_or_else(|| std::env::consts::OS.to_owned()),
                executable: std::env::current_exe().ok(),
                profile: self.profile_dir.clone(),
                config: self.paths.dir.clone(),
                flag_switches: axion_config::flag_switches(&self.config.internal)
                    .into_iter()
                    .map(|(name, value)| match value {
                        Some(value) => format!("--{name}={value}"),
                        None => format!("--{name}"),
                    })
                    .collect(),
                diagnostics: self.config.internal.allow_diagnostic_pages,
            }),
            Page::Drm => about::drm_json(&about::DrmInfo {
                registration: axion_engine::drm::registration(),
                profile_widevine: axion_engine::components::widevine(&self.profile_dir),
                hint: axion_engine::drm::read_hint(&self.profile_dir),
                codecs: axion_engine::drm::codec_build_if_ready(),
                libcef: std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("libcef.so"))),
                auto_register: self.config.media.widevine_auto_register,
            }),
            // The warning's data is in its address: only the page's first pull needs an answer.
            Page::Warning | Page::Crashed | Page::Error => "{}".to_owned(),
            Page::Components => about::components_json(
                &axion_engine::components::widevine(&self.profile_dir),
                &axion_engine::components::scan(&self.profile_dir),
            ),
        })
    }

    /// Publishes the page's data; whether it changed.
    fn publish_internal(&mut self, page: Page) -> bool {
        match self.internal_data(page) {
            Some(json) => self.internal.borrow().hub.publish(page, json),
            None => false,
        }
    }

    /// Tells every tab that shows `page` to pull its data again.
    fn refresh_internal_pages(&mut self, page: Page) {
        let views: Vec<ViewId> = self
            .tabs
            .all()
            .iter()
            .chain(self.parked.all())
            .filter(|t| internal::page_of_url(&t.url) == Some(page))
            .map(|t| t.view)
            .collect();
        for view in views {
            self.engine.run_script(view, REFRESH_SCRIPT, false);
        }
    }

    /// A message from one of Axion's pages. Returns whether `host` is one of them (the message
    /// is then dealt with, or dropped).
    pub(super) fn internal_pages_message(&mut self, view: ViewId, host: &str, message: &str) -> bool {
        let Some(page) = Page::from_host(host) else { return false };
        // Only the page the tab shows may act, and private tabs only on pages that are for them.
        let shown = find_tab(&self.tabs, &self.parked, view)
            .filter(|t| internal::page_of_url(&t.url) == Some(page))
            .map(|t| t.private);
        let Some(private) = shown else {
            tracing::debug!(host, "message from an axion:// page that isn't shown");
            return true;
        };
        if private && !page.private_allowed() {
            return true;
        }
        self.sync_internal_theme();
        match page {
            Page::Tasks => self.tasks_message(message),
            Page::Bookmarks => self.bookmarks_message(message),
            Page::Flags => self.flags_message(message),
            Page::Extensions => self.extensions_message(message),
            Page::Shortcuts => self.shortcuts_message(message),
            Page::About | Page::Components | Page::Drm => self.about_message(message),
            Page::Warning => self.warning_message(view, message),
            Page::Crashed => self.crashed_message(view, message),
            // The error page has no channel: Try Again and the search offer are plain script and links.
            Page::Error => {}
        }
        if self.publish_internal(page) {
            self.refresh_internal_pages(page);
        } else if message.contains("\"load\"") {
            // The first pull may have been refused before any data existed.
            self.refresh_internal_pages(page);
        }
        true
    }

    fn tasks_message(&mut self, message: &str) {
        match tasks::parse(message) {
            Some(tasks::Message::End(id)) => {
                let got = tasks::endable(&self.internal.borrow().processes.latest(), id);
                if let Some(pid) = got {
                    tracing::info!(pid, "task manager: ending a renderer process");
                    axion_engine::cef::terminate_process(pid);
                }
            }
            Some(tasks::Message::Activate(view)) => {
                if let Some(index) = self.tabs.index_of(ViewId(view)) {
                    self.select_tab(index);
                }
            }
            Some(tasks::Message::Load) | None => {}
        }
    }

    fn bookmarks_message(&mut self, message: &str) {
        let Some(message) = bookmarks::parse(message) else { return };
        let now = unix_now();
        match message {
            bookmarks::Message::Load => {}
            bookmarks::Message::Open { url, new_tab } => {
                let Some(url) = bookmarks::usable_url(&url) else { return };
                if new_tab {
                    if let Err(e) = self.open_tab(&url, true) {
                        tracing::warn!("opening the bookmark failed: {e:#}");
                    }
                } else {
                    self.navigate_to(url);
                }
            }
            bookmarks::Message::Add { title, url, folder } => {
                let Some(url) = bookmarks::usable_url(&url) else {
                    return;
                };
                let Some(store) = self.store.as_ref() else { return };
                if store.bookmark_for(&url).ok().flatten().is_some() {
                    return;
                }
                let title = if title.is_empty() { url.clone() } else { title };
                match store.add_bookmark(&url, &title, now) {
                    Ok(id) => {
                        if !folder.is_empty()
                            && let Err(e) = store.update_bookmark(id, &title, &url, &folder)
                        {
                            tracing::warn!("filing the bookmark failed: {e}");
                        }
                    }
                    Err(e) => tracing::warn!("adding the bookmark failed: {e}"),
                }
                self.bookmarks_changed = true;
            }
            bookmarks::Message::Update { id, title, url, folder } => {
                let Some(url) = bookmarks::usable_url(&url) else {
                    return;
                };
                let Some(store) = self.store.as_ref() else { return };
                let title = if title.is_empty() { url.clone() } else { title };
                match store.update_bookmark(id, &title, &url, &folder) {
                    Ok(true) => self.bookmarks_changed = true,
                    Ok(false) => {}
                    Err(e) => tracing::warn!("changing the bookmark failed: {e}"),
                }
            }
            bookmarks::Message::Remove(id) => {
                if let Some(store) = self.store.as_ref() {
                    if let Err(e) = store.remove_bookmark(id) {
                        tracing::warn!("removing the bookmark failed: {e}");
                    }
                    self.bookmarks_changed = true;
                }
            }
            bookmarks::Message::Copy(url) => {
                if let Some(clipboard) = &mut self.clipboard
                    && clipboard.set_text(url).is_ok()
                {}
            }
        }
    }

    fn flags_message(&mut self, message: &str) {
        let Some(message) = flag_pages::parse(message) else { return };
        if message == flag_pages::Message::Relaunch {
            self.restart_to_apply_settings();
            return;
        }
        if flag_pages::apply(&mut self.config.internal, &message) {
            self.config_dirty_since.get_or_insert(Instant::now());
            self.refresh_settings();
        }
    }

    fn extensions_message(&mut self, message: &str) {
        use extension_pages::Message;
        let Some(message) = extension_pages::parse(message) else { return };
        match message {
            Message::Load => {}
            Message::Toggle { id, on } => {
                self.extensions.borrow_mut().set_enabled(&id, on, self.store.as_ref())
            }
            Message::Remove(id) => {
                self.extensions.borrow_mut().remove(&id, self.store.as_ref());
                self.web_store_configure_all();
            }
            Message::Options(id) => {
                let url = self
                    .extensions
                    .borrow()
                    .get(&id)
                    .filter(|e| e.enabled && e.running && !e.broken)
                    .and_then(|e| e.options_page.as_ref().map(|p| crate::extensions::page_url(&e.id, p)));
                if let Some(url) = url
                    && let Err(e) = self.open_tab(&url, true)
                {
                    tracing::warn!("opening the extension's options failed: {e:#}");
                }
            }
            Message::InstallFolder => self.extensions.borrow().choose(crate::extensions::Pick::Folder),
            Message::InstallPackage => self.extensions.borrow().choose(crate::extensions::Pick::Package),
            Message::CheckUpdates => {
                let started = self.extensions.borrow_mut().check_updates(
                    self.store.as_ref(),
                    &self.config.extensions,
                    &axion_engine::cef::cef_version(),
                    unix_now(),
                );
                if !started {}
            }
            Message::OpenStore => {
                if let Err(e) = self.open_tab("https://chromewebstore.google.com/", true) {
                    tracing::warn!("opening the Web Store failed: {e:#}");
                }
            }
            Message::Relaunch => {
                let id = self.account_id.clone();
                self.relaunch_into(&id);
            }
        }
    }

    fn shortcuts_message(&mut self, message: &str) {
        if shortcuts::parse(message) == Some(shortcuts::Message::Settings) {
            self.open_settings_page(Category::Keyboard);
        }
    }

    fn about_message(&mut self, message: &str) {
        match about::parse(message) {
            Some(about::Message::Open(page)) => self.open_internal_page(page),
            Some(about::Message::Settings) => self.open_settings_page(Category::About),
            Some(about::Message::Diagnostic(name)) => {
                if self.config.internal.allow_diagnostic_pages
                    && let Some(url) = chrome_urls::diagnostic_url(&name)
                    && let Err(e) = self.open_tab(&url, true)
                {
                    tracing::warn!("opening {url} failed: {e:#}");
                }
            }
            Some(about::Message::DrmReport(report)) => tracing::info!(report, "drm probe"),
            Some(about::Message::Load) | None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_os_name() {
        assert_eq!(
            os_name("NAME=\"Arch\"\nPRETTY_NAME=\"CachyOS Linux\"\nID=cachyos\n").as_deref(),
            Some("CachyOS Linux")
        );
        assert_eq!(os_name("PRETTY_NAME=Debian\n").as_deref(), Some("Debian"));
        assert_eq!(os_name("NAME=x\n"), None);
        assert_eq!(os_name("PRETTY_NAME=\"\"\n"), None);
    }
}
