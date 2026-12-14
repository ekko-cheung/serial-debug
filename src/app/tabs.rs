use gpui::{
    App, Context, Div, Entity, EntityId, ScrollHandle, Subscription, Window, div, prelude::*, px,
    rgb,
};

use crate::storage::{self, AppConfig, TabsConfig};

use super::ui::{ACCENT, BG, BORDER, CTRL, CTRL_HOVER, GREEN, MUTED, PANEL, TEXT};
use super::{SerialApp, SessionEvent};

struct Tab {
    session: Entity<SerialApp>,
    _events: Subscription,
}

/// The window's tab bar and the serial sessions it owns.
pub(crate) struct SerialTabs {
    tabs: Vec<Tab>,
    active: usize,
    tab_scroll: ScrollHandle,
}

impl SerialTabs {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let config = storage::load();
        let mut this = Self {
            tabs: Vec::new(),
            active: 0,
            tab_scroll: ScrollHandle::new(),
        };
        for config in config.tabs {
            this.add_tab(config, cx);
        }
        if this.tabs.is_empty() {
            this.add_tab(AppConfig::default(), cx);
        }
        this.active = config.active_tab.min(this.tabs.len() - 1);
        this.tab_scroll.scroll_to_item(this.active);
        this
    }

    fn add_tab(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        let selected_ports: Vec<_> = self
            .tabs
            .iter()
            .map(|tab| tab.session.read(cx).settings.port_name.clone())
            .collect();
        let tabs = cx.weak_entity();
        let session = cx.new(|cx| SerialApp::new(config, tabs, &selected_ports, cx));
        let events = cx.subscribe(&session, |this, _, event, cx| {
            if matches!(event, SessionEvent::ConfigChanged) {
                this.save(cx);
            }
            cx.notify();
        });
        self.tabs.push(Tab {
            session,
            _events: events,
        });
    }

    pub(super) fn port_in_use(&self, port: &str, requesting_tab: EntityId, cx: &App) -> bool {
        self.tabs.iter().any(|tab| {
            tab.session.entity_id() != requesting_tab && {
                let session = tab.session.read(cx);
                session.conn.is_some() && session.settings.port_name == port
            }
        })
    }

    fn save(&self, cx: &App) {
        storage::save(&TabsConfig {
            tabs: self
                .tabs
                .iter()
                .map(|tab| tab.session.read(cx).config(cx))
                .collect(),
            active_tab: self.active,
        });
    }

    fn tab_index(&self, id: EntityId) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.session.entity_id() == id)
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs[self.active].session.update(cx, |session, cx| {
            if session.open_dropdown.take().is_some() {
                cx.notify();
            }
        });
        self.active = index;
        self.tabs[index].session.read(cx).focus(window, cx);
        self.tab_scroll.scroll_to_item(index);
        self.save(cx);
        cx.notify();
    }

    fn close_tab(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tab_index(id) else {
            return;
        };
        if self.tabs.len() == 1 {
            return;
        }

        self.tabs.remove(index);
        if index == self.active {
            self.active = index.min(self.tabs.len() - 1);
            self.tabs[self.active].session.read(cx).focus(window, cx);
            self.tab_scroll.scroll_to_item(self.active);
        } else if index < self.active {
            self.active -= 1;
        }
        self.save(cx);
        cx.notify();
    }

    fn tab_button(&self, index: usize, tab: &Tab, cx: &Context<Self>) -> Div {
        let id = tab.session.entity_id();
        let session = tab.session.read(cx);
        let label = if session.using_modbus_tcp() {
            format!("Modbus TCP {}", index + 1)
        } else if session.settings.port_name.is_empty() {
            format!("串口 {}", index + 1)
        } else {
            session.settings.port_name.clone()
        };
        let active = index == self.active;
        div()
            .flex_none()
            .flex()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(if active { ACCENT } else { BORDER }))
            .bg(rgb(if active { CTRL } else { PANEL }))
            .child(
                div()
                    .id(("select-serial-tab", id))
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(CTRL_HOVER)))
                    .child(
                        div()
                            .flex_none()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(if session.connected() { GREEN } else { MUTED })),
                    )
                    .child(div().min_w_0().max_w(px(160.)).truncate().child(label))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(index) = this.tab_index(id)
                            && index != this.active
                        {
                            this.activate(index, window, cx);
                        }
                    })),
            )
            .when(self.tabs.len() > 1, |tab| {
                tab.child(
                    div()
                        .id(("close-serial-tab", id))
                        .size(px(22.))
                        .mr_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .text_color(rgb(MUTED))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(CTRL_HOVER)).text_color(rgb(TEXT)))
                        .child("×")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_tab(id, window, cx);
                        })),
                )
            })
    }
}

impl Render for SerialTabs {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let add = SerialApp::button("add-serial-tab", "+ 新建标签页", false)
            .flex_none()
            .on_click(cx.listener(|this, _, window, cx| {
                let mut config = this.tabs[this.active].session.read(cx).config(cx);
                config.settings.port_name.clear();
                this.add_tab(config, cx);
                this.activate(this.tabs.len() - 1, window, cx);
            }));

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .bg(rgb(PANEL))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .text_size(px(13.))
                    .text_color(rgb(TEXT))
                    .font_family("Microsoft YaHei UI")
                    .child(
                        div()
                            .id("serial-tabs")
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .overflow_x_scroll()
                            .track_scroll(&self.tab_scroll)
                            .children(
                                self.tabs
                                    .iter()
                                    .enumerate()
                                    .map(|(index, tab)| self.tab_button(index, tab, cx)),
                            ),
                    )
                    .child(add),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(self.tabs[self.active].session.clone()),
            )
    }
}
