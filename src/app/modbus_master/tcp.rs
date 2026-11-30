use gpui::{ClickEvent, Context, Div, div, prelude::*, px, rgb};

use crate::modbus::{Transport, tcp};
use crate::model::Dir;

use super::super::ui::{ACCENT, RED};
use super::{Mode, SerialApp};

impl SerialApp {
    pub(in crate::app) fn using_modbus_tcp(&self) -> bool {
        self.mode == Mode::Modbus && self.modbus.transport == Transport::Tcp
    }

    pub(in crate::app) fn modbus_tcp_connecting(&self) -> bool {
        self.modbus.tcp_conn.as_ref().is_some_and(|c| !c.connected)
    }

    pub(in crate::app) fn modbus_transport_buttons(&self, cx: &Context<Self>) -> Div {
        div().flex().gap_1().children(
            [
                ("modbus-rtu", "RTU", Transport::Rtu),
                ("modbus-tcp", "TCP", Transport::Tcp),
            ]
            .map(|(id, label, transport)| {
                Self::button(id, label, self.modbus.transport == transport)
                    .flex_1()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.modbus.transport != transport {
                            this.stop_modbus("已切换 Modbus 传输方式");
                            this.close_modbus_tcp();
                            this.modbus.transport = transport;
                            this.open_dropdown = None;
                            this.status = None;
                            this.save(cx);
                            cx.notify();
                        }
                    }))
            }),
        )
    }

    pub(in crate::app) fn modbus_tcp_panel(&self, cx: &Context<Self>) -> Div {
        let connected = self.modbus_connected();
        let connecting = self.modbus_tcp_connecting();
        let label = if connected {
            "断开 TCP"
        } else if connecting {
            "取消连接"
        } else {
            "连接 TCP"
        };
        let color = if connected || connecting { RED } else { ACCENT };
        let endpoint = if connected || connecting {
            div()
                .child(Self::field(
                    "主机",
                    self.modbus.tcp_host.read(cx).text().to_string(),
                ))
                .child(Self::field(
                    "端口",
                    self.modbus.tcp_port.read(cx).text().to_string(),
                ))
                .flex()
                .flex_col()
                .gap_2()
        } else {
            div()
                .child(Self::field("主机", self.modbus.tcp_host.clone()))
                .child(Self::field("端口", self.modbus.tcp_port.clone()))
                .flex()
                .flex_col()
                .gap_2()
        };
        Self::card(
            "Modbus TCP",
            div().flex().flex_col().gap_3().child(endpoint).child(
                Self::button("modbus-tcp-connect", label, true)
                    .h(px(34.))
                    .bg(rgb(color))
                    .border_color(rgb(color))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_modbus_tcp(cx)),
                    ),
            ),
        )
    }

    fn toggle_modbus_tcp(&mut self, cx: &mut Context<Self>) {
        if self.close_modbus_tcp() {
            self.stop_modbus("TCP 连接已关闭");
            self.set_status("TCP 连接已关闭", false);
        } else {
            let host = self.modbus.tcp_host.read(cx).text().trim();
            let host = host
                .strip_prefix('[')
                .and_then(|host| host.strip_suffix(']'))
                .unwrap_or(host);
            let port = self.modbus.tcp_port.read(cx).text().trim().parse::<u16>();
            match (host, port) {
                ("", _) => self.set_status("请输入主机名或 IP 地址", true),
                (_, Ok(port)) if port != 0 => match tcp::Connection::open(host.to_owned(), port) {
                    Ok(conn) => {
                        self.modbus.tcp_conn = Some(conn);
                        self.set_status("正在连接 Modbus TCP…", false);
                    }
                    Err(e) => self.set_status(format!("无法启动 Modbus TCP 连接: {e}"), true),
                },
                _ => self.set_status("TCP 端口必须在 1..=65535", true),
            }
        }
        self.save(cx);
        cx.notify();
    }

    pub(in crate::app) fn close_modbus_tcp(&mut self) -> bool {
        self.modbus.tcp_conn.take().is_some()
    }

    pub(in crate::app) fn drain_modbus_tcp(&mut self) -> bool {
        let mut changed = false;
        for _ in 0..tcp::EVENT_QUEUE_SIZE {
            let Some(conn) = &mut self.modbus.tcp_conn else {
                break;
            };
            let Ok(event) = conn.events.try_recv() else {
                break;
            };
            changed = true;
            match event {
                tcp::Event::Connected => {
                    conn.connected = true;
                    self.set_status("Modbus TCP 已连接", false);
                }
                tcp::Event::Sent(frame) => {
                    self.tx_bytes += frame.len() as u64;
                    self.push_entry(Dir::Tx, frame);
                }
                tcp::Event::Frame(frame) => self.handle_modbus_tcp_frame(frame),
                tcp::Event::Error(err) => {
                    self.close_modbus_tcp();
                    self.stop_modbus(&err);
                    self.set_status(err, true);
                }
            }
        }
        changed
    }
}
