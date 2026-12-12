//! Diálogo de configuración del TTS del chat (StreamElements).

use super::main_view::MainView;
use super::palette;
use crate::config::TtsSettings;
use crate::i18n::tr;
use crate::tts::{TtsEngine, VOICES};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

pub fn open(main: Entity<MainView>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let current = main.read(cx).config.tts.clone();
    let dialog_entity = cx.new(|cx| TtsDialog::new(main, current, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(tr("TTS del chat (StreamElements)", "Chat TTS (StreamElements)"))
            .w(px(460.))
            .child(dialog_entity.clone())
    });
}

struct TtsDialog {
    main: Entity<MainView>,
    enabled: bool,
    jwt: Entity<InputState>,
    voice: String,
    volume: f32,
    prefix: Entity<InputState>,
    read_author: bool,
    ignore_commands: bool,
    max_chars: usize,
    testing: bool,
    status: Option<(bool, String)>,
}

impl TtsDialog {
    fn new(main: Entity<MainView>, settings: TtsSettings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let jwt = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.jwt_token)
                .placeholder(tr("Token JWT de StreamElements", "StreamElements JWT token"))
                .masked(true)
        });
        let prefix = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.prefix)
                .placeholder(tr("!tts (vacío = todo el chat)", "!tts (empty = all chat)"))
        });
        Self {
            main,
            enabled: settings.enabled,
            jwt,
            voice: if settings.voice.trim().is_empty() { "Mia".into() } else { settings.voice },
            volume: settings.volume.clamp(0.0, 1.5),
            prefix,
            read_author: settings.read_author,
            ignore_commands: settings.ignore_commands,
            max_chars: settings.max_chars,
            testing: false,
            status: None,
        }
    }

    fn collect(&self, cx: &App) -> TtsSettings {
        TtsSettings {
            enabled: self.enabled,
            jwt_token: self.jwt.read(cx).value().trim().to_string(),
            voice: self.voice.clone(),
            volume: self.volume,
            prefix: self.prefix.read(cx).value().trim().to_string(),
            read_author: self.read_author,
            max_chars: self.max_chars,
            ignore_commands: self.ignore_commands,
        }
    }

    fn test_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.testing {
            return;
        }
        let settings = self.collect(cx);
        let tts = self.main.read(cx).tts.clone();
        self.testing = true;
        self.status = None;
        cx.notify();
        let sample = tr("Hola, prueba de voz en RustLive.", "Hello, voice test in RustLive.").to_string();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { TtsEngine::speak_now(&tts, settings, sample) })
                .await;
            this.update(cx, |this, cx| {
                this.testing = false;
                this.status = Some(match result {
                    Ok(()) => (true, tr("Prueba reproducida correctamente.", "Test played successfully.").into()),
                    Err(e) => (false, format!("{e:#}")),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.collect(cx);
        self.main.update(cx, |m, cx| m.set_tts(settings, cx));
        window.close_dialog(cx);
    }
}

impl Render for TtsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let label = |text: &'static str| div().text_xs().font_semibold().text_color(muted).child(text);

        let voice_label = VOICES
            .iter()
            .find(|(id, _)| *id == self.voice)
            .map(|(_, label)| (*label).to_string())
            .unwrap_or_else(|| self.voice.clone());
        let weak = cx.entity().downgrade();
        let current_voice = self.voice.clone();
        let voice_menu = Button::new("tts-voice")
            .outline()
            .small()
            .label(voice_label)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for &(id, name) in VOICES {
                    let weak = weak.clone();
                    let checked = id == current_voice;
                    menu = menu.item(PopupMenuItem::new(name).checked(checked).on_click(move |_, _, cx| {
                        weak.update(cx, |this, cx| {
                            this.voice = id.to_string();
                            cx.notify();
                        })
                        .ok();
                    }));
                }
                menu
            });

        let vol_pct = (self.volume * 100.0).round() as i32;
        let vol_presets = [0.25f32, 0.50, 0.75, 1.00].into_iter().map(|v| {
            let pct = (v * 100.0) as i32;
            let active = (self.volume - v).abs() < 0.04;
            let btn = Button::new(("tts-vol", pct as usize)).xsmall().label(format!("{pct}%"));
            let btn = if active { btn.primary() } else { btn.outline() };
            btn.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.volume = v;
                cx.notify();
            }))
        });

        let char_presets = [150usize, 250, 400].into_iter().map(|limit| {
            let active = self.max_chars == limit;
            let btn = Button::new(("tts-chars", limit)).xsmall().label(format!("{limit}"));
            let btn = if active { btn.primary() } else { btn.outline() };
            btn.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.max_chars = limit;
                cx.notify();
            }))
        });

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_sm().font_medium().child(tr("Habilitar TTS del chat", "Enable chat TTS")))
                    .child(Switch::new("tts-enabled").checked(self.enabled).on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.enabled = *on;
                        cx.notify();
                    }))),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(label(tr("TOKEN JWT DE STREAMELEMENTS", "STREAMELEMENTS JWT TOKEN")))
                    .child(Input::new(&self.jwt).small().mask_toggle())
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(tr("Se guarda localmente en tu config.json.", "Saved locally in your config.json.")),
                    ),
            )
            .child(
                h_flex()
                    .gap_4()
                    .items_center()
                    .child(v_flex().gap_1p5().child(label(tr("VOZ", "VOICE"))).child(voice_menu))
                    .child(
                        v_flex()
                            .gap_1p5()
                            .child(label(tr("VOLUMEN", "VOLUME")))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .children(vol_presets)
                                    .child(div().text_xs().text_color(muted).pl_1().child(format!("{vol_pct}%"))),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(label(tr("PREFIJO (OPCIONAL)", "PREFIX (OPTIONAL)")))
                    .child(Input::new(&self.prefix).small()),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_sm().child(tr("Leer nombre de quien escribe", "Read author name")))
                    .child(Switch::new("tts-author").small().checked(self.read_author).on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.read_author = *on;
                        cx.notify();
                    }))),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_sm().child(tr("Ignorar comandos (!...)", "Ignore commands (!...)")))
                    .child(Switch::new("tts-ignore-cmd").small().checked(self.ignore_commands).on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.ignore_commands = *on;
                        cx.notify();
                    }))),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_sm().child(tr("Máximo de caracteres", "Max characters")))
                    .child(h_flex().gap_1().children(char_presets)),
            )
            .when_some(self.status.clone(), |el, (ok, msg)| {
                let color = if ok { palette::ok() } else { palette::live() };
                el.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded(theme.radius)
                        .bg(color.opacity(0.12))
                        .text_color(color)
                        .text_xs()
                        .child(msg),
                )
            })
            .child(
                h_flex()
                    .pt_2()
                    .gap_2()
                    .child(
                        Button::new("tts-test")
                            .outline()
                            .small()
                            .loading(self.testing)
                            .disabled(self.testing)
                            .label(tr("Probar voz", "Test voice"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.test_voice(window, cx))),
                    )
                    .child(
                        Button::new("tts-clear")
                            .ghost()
                            .small()
                            .label(tr("Detener", "Stop"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.main.read(cx).tts.clear();
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("tts-save")
                            .primary()
                            .small()
                            .label(tr("Guardar", "Save"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.save_and_close(window, cx))),
                    ),
            )
    }
}
