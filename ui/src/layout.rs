//! The page's frame: header, the editors, the side panels. Owned by agent B.
//! The bootstrap's placeholder stacks every panel in one column.

use crate::panels;
use leptos::prelude::*;

/// The whole page.
#[component]
pub fn Layout() -> impl IntoView {
    view! {
        <div class="p101-app">
            <header class="p101-header">
                <h1>"Parsec101"</h1>
                <panels::status::StatusPanel />
            </header>
            <main class="p101-main">
                <section class="p101-editors">
                    <panels::source::SourcePanel />
                    <panels::tests::TestsPanel />
                </section>
                <aside class="p101-rail">
                    <panels::match_info::MatchInfoPanel />
                    <panels::error::ErrorPanel />
                    <panels::debugger::DebuggerPanel />
                    <panels::quickref::QuickrefPanel />
                    <panels::gallery::GalleryPanel />
                    <panels::share::SharePanel />
                </aside>
            </main>
        </div>
    }
}
