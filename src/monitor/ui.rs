use super::{Input, Monitor, Reading};
use crate::{AnalysisResult, is_clean_period, is_clean_phase};
use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, Ui, pos2, vec2};

const BG: Color32 = Color32::from_rgb(18, 22, 27);
const PLOT: Color32 = Color32::from_rgb(12, 16, 21);
const GRID: Color32 = Color32::from_rgb(40, 49, 58);
const TEXT: Color32 = Color32::from_rgb(232, 239, 243);
const MUTED: Color32 = Color32::from_rgb(156, 172, 184);
pub(super) const GREEN: Color32 = Color32::from_rgb(170, 236, 127);
pub(super) const BLUE: Color32 = Color32::from_rgb(108, 201, 250);
pub(super) const AMBER: Color32 = Color32::from_rgb(255, 187, 105);

fn caption(text: &str) -> RichText {
    RichText::new(text).size(12.0).color(MUTED).strong()
}

impl Monitor {
    pub(super) fn show(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(22))
            .show(ctx, |ui| {
                ui.visuals_mut().override_text_color = Some(TEXT);
                ui.visuals_mut().selection.bg_fill = Color32::from_rgb(47, 80, 100);
                ui.spacing_mut().button_padding = vec2(12.0, 7.0);
                ui.spacing_mut().interact_size.y = 29.0;
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(33.0, 26.0), Sense::hover());
                    for (i, height) in [5., 14., 25., 10., 17., 6.].into_iter().enumerate() {
                        let center = icon.left_center() + vec2(2. + i as f32 * 5., 0.);
                        ui.painter().rect_filled(
                            egui::Rect::from_center_size(center, vec2(3., height)),
                            1.,
                            GREEN,
                        );
                    }
                    ui.label(RichText::new("midijitter").size(23.).strong());
                    ui.add_space(6.);
                    ui.label(caption("MIDI CLOCK   /   24 PPQN"));
                    ui.add_space(14.);
                    let tempo = match self.reading.as_ref() {
                        Reading::Live(r) => format!("{:.2}", r.measured_bpm),
                        _ => "—".into(),
                    };
                    ui.label(RichText::new(tempo).monospace().size(23.));
                    ui.label(caption("BPM"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (status, color) = match self.reading.as_ref() {
                            Reading::Error(_) => ("ERROR", AMBER),
                            _ if self.session.is_none() => ("STOPPED", MUTED),
                            Reading::Waiting => ("WAITING FOR CLOCK", MUTED),
                            Reading::Acquiring => ("ACQUIRING", BLUE),
                            Reading::Silent => ("NO CLOCK", AMBER),
                            Reading::Live(_) if self.input == Input::Demo => ("DEMO", BLUE),
                            Reading::Live(_) => ("LIVE", GREEN),
                        };
                        ui.label(RichText::new(status).strong().color(color));
                        let (dot, _) = ui.allocate_exact_size(vec2(8., 8.), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4., color);
                    });
                });
                ui.add_space(14.);
                self.controls(ui);
                ui.add_space(12.);
                ui.separator();
                ui.add_space(9.);
                let report = match self.reading.as_ref() {
                    Reading::Live(r) => Some(r.as_ref()),
                    _ => None,
                };
                metrics(ui, report, &mut self.raw);
                ui.add_space(14.);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.period, false, "Phase error");
                    ui.selectable_value(&mut self.period, true, "Period error");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(caption(if self.raw {
                            "Raw   /   ms"
                        } else {
                            "Filtered   /   ms"
                        }));
                        if self.raw
                            && let Some(r) = report
                        {
                            let excluded = if self.period {
                                r.exclusions.excluded_from_period_statistics
                                    - r.startup.transient_events
                            } else {
                                r.exclusions.anomalous_events + r.exclusions.duplicate_events
                            };
                            if excluded > 0 {
                                ui.label(
                                    RichText::new(format!(
                                        "{excluded} excluded from filtered view"
                                    ))
                                    .color(AMBER)
                                    .size(12.),
                                );
                            }
                        }
                    });
                });
                ui.add_space(6.);
                let hint = match self.reading.as_ref() {
                    Reading::Error(message) => message.as_str(),
                    Reading::Silent => "Clock paused. Waiting for new ticks…",
                    Reading::Acquiring => "Waiting for a stable clock cadence…",
                    Reading::Waiting if self.session.is_none() => self
                        .discovery_error
                        .as_deref()
                        .unwrap_or("Select a source and press Start to monitor MIDI Clock."),
                    Reading::Waiting if self.input == Input::Manual => {
                        "Link your MIDI output to midijitter-monitor:input_1 in your patchbay."
                    }
                    _ => "Waiting for MIDI Clock…",
                };
                plot(ui, report, self.seconds, self.period, self.raw, hint);
                ui.add_space(9.);
                ui.horizontal(|ui| {
                    for (label, value) in [
                        (
                            "Clocks",
                            report.map(|r| r.rows.len() - r.exclusions.transient_events),
                        ),
                        (
                            "Missing",
                            report.map(|r| r.exclusions.inferred_missing_ticks),
                        ),
                        ("Duplicates", report.map(|r| r.exclusions.duplicate_events)),
                        ("Anomalies", report.map(|r| r.exclusions.anomalous_events)),
                    ] {
                        ui.label(RichText::new(label).color(MUTED));
                        let warn = label != "Clocks" && value.unwrap_or_default() > 0;
                        ui.label(
                            RichText::new(value.map_or_else(|| "—".into(), |n| n.to_string()))
                                .monospace()
                                .color(if warn { AMBER } else { TEXT }),
                        );
                        ui.add_space(12.);
                    }
                });
            });
    }

    fn controls(&mut self, ui: &mut Ui) {
        let running = self.session.is_some();
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!running, |ui| {
                let prior = self.input.clone();
                ui.label(caption("INPUT"));
                egui::ComboBox::from_id_salt("source")
                    .width((ui.available_width() - 370.).max(205.))
                    .truncate()
                    .selected_text(self.input.label())
                    .show_ui(ui, |ui| {
                        if let Some(error) = &self.discovery_error {
                            ui.colored_label(AMBER, error);
                        }
                        for input in self
                            .ports
                            .iter()
                            .cloned()
                            .map(Input::Port)
                            .chain([Input::Manual, Input::Demo])
                        {
                            let text = input.label();
                            ui.selectable_value(&mut self.input, input, text);
                        }
                    });
                if ui.button("Refresh").clicked() {
                    self.refresh();
                    self.reading = Default::default();
                }
                if self.input != prior {
                    self.reading = Default::default();
                }
                ui.add_space(10.);
                ui.label(caption("WINDOW"));
                egui::ComboBox::from_id_salt("window")
                    .width(68.)
                    .selected_text(format!("{} s", self.seconds))
                    .show_ui(ui, |ui| {
                        for seconds in [2, 5, 10, 30] {
                            ui.selectable_value(&mut self.seconds, seconds, format!("{seconds} s"));
                        }
                    });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (name, fill) = if running {
                    ("Stop", TEXT)
                } else {
                    ("Start", GREEN)
                };
                if ui
                    .add_sized(
                        [90., 31.],
                        egui::Button::new(RichText::new(name).color(BG).strong()).fill(fill),
                    )
                    .clicked()
                {
                    if running {
                        self.session = None;
                        self.reading = Default::default();
                    } else {
                        self.start();
                    }
                }
            });
        });
    }
}

fn metrics(ui: &mut Ui, report: Option<&AnalysisResult>, raw: &mut bool) {
    let values = |raw: bool| {
        report.map(|r| {
            let (phase, period) = if raw {
                (&r.raw_phase, &r.raw_period)
            } else {
                (&r.phase, &r.period)
            };
            [
                phase.rms_ns,
                phase.p99_absolute_ns,
                phase.minimum_ns.abs().max(phase.maximum_ns.abs()),
                period.rms_error_ns,
            ]
        })
    };
    ui.columns(5, |cols| {
        cols[0].label(caption("JITTER   /   ms"));
        cols[0].selectable_value(raw, true, "Raw").on_hover_text(
            "All clocks after startup, including anomalies and duplicate timestamps.",
        );
        cols[0]
            .selectable_value(raw, false, "Filtered")
            .on_hover_text("Valid clocks and clean one-tick intervals only.");
        for (col, name) in
            cols[1..]
                .iter_mut()
                .zip(["PHASE RMS", "PHASE P99", "PHASE PEAK", "PERIOD RMS"])
        {
            col.vertical_centered(|ui| ui.label(caption(name)));
        }
        for show_raw in [true, false] {
            let row = values(show_raw);
            let color = if *raw == show_raw { TEXT } else { MUTED };
            for (i, col) in cols[1..].iter_mut().enumerate() {
                let value = row.map_or_else(|| "—".into(), |ns| format!("{:.3}", ns[i] / 1e6));
                col.add_sized(
                    [col.available_width(), 29.],
                    egui::Label::new(RichText::new(value).monospace().size(20.).color(color)),
                );
            }
        }
    });
}

fn plot(
    ui: &mut Ui,
    report: Option<&AnalysisResult>,
    seconds: u32,
    period: bool,
    raw: bool,
    hint: &str,
) {
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), (ui.available_height() - 43.).max(95.)),
        Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 5., PLOT);
    let area = egui::Rect::from_min_max(rect.min + vec2(58., 18.), rect.max - vec2(24., 27.));
    let color = if period { BLUE } else { GREEN };
    let mut points = Vec::new();
    let mut peak = 0.05_f32;
    if let Some(r) = report {
        let newest = r.rows.last().unwrap().timestamp_ns;
        let rows = &r.rows[r.startup.transient_events..];
        for (i, row) in rows.iter().enumerate() {
            let (value, clean) = if period {
                if i == 0 {
                    continue;
                }
                let before = &rows[i - 1];
                (
                    (row.timestamp_ns - before.timestamp_ns) as f64 - r.fitted_period_ns,
                    is_clean_period(before, row),
                )
            } else {
                (row.phase_error_ns, is_clean_phase(row))
            };
            if !raw && !clean {
                continue;
            }
            let ms = (value / 1e6) as f32;
            peak = peak.max(ms.abs());
            points.push((
                i,
                (newest - row.timestamp_ns) as f32 / 1e9,
                ms,
                clean,
                row.missing_before,
            ));
        }
    }
    let base = 10_f32.powf(peak.log10().floor());
    let limit = (peak / base).ceil() * base;
    let font = FontId::monospace(11.);
    for i in 0..=4 {
        let fraction = i as f32 / 4.;
        let y = area.top() + area.height() * fraction;
        let x = area.left() + area.width() * fraction;
        painter.hline(
            area.x_range(),
            y,
            Stroke::new(1_f32, if i == 2 { Color32::from_gray(90) } else { GRID }),
        );
        painter.vline(x, area.y_range(), Stroke::new(1_f32, GRID));
        painter.text(
            pos2(area.left() - 9., y),
            Align2::RIGHT_CENTER,
            format!("{:.3}", limit * (1. - 2. * fraction)),
            font.clone(),
            MUTED,
        );
        let label = if i == 4 {
            "0 s".into()
        } else {
            format!("−{} s", seconds as f32 * (1. - fraction))
        };
        painter.text(
            pos2(x, area.bottom() + 13.),
            Align2::CENTER_CENTER,
            label,
            font.clone(),
            MUTED,
        );
    }
    if report.is_none() {
        let text = painter.layout(
            hint.to_owned(),
            FontId::proportional(15.),
            TEXT,
            area.width() - 40.,
        );
        let label = egui::Rect::from_center_size(area.center(), text.size());
        painter.rect_filled(label.expand(10.), 4., BG);
        painter.galley(label.min, text, TEXT);
        return;
    }
    let mut previous = None;
    let mut nearest = None;
    let hover = response.hover_pos().filter(|p| area.contains(*p));
    for (index, age, ms, clean, missing) in points {
        let p = pos2(
            area.right() - area.width() * age / seconds as f32,
            area.center().y - ms / limit * area.height() * 0.5,
        );
        if let Some((last, q)) = previous
            && index == last + 1
            && (raw || missing == 0)
        {
            painter.line_segment([q, p], Stroke::new(1.35_f32, color));
        }
        if clean {
            painter.circle_filled(p, 1.45, color);
        } else {
            painter.circle_filled(p, 3.5, AMBER);
        }
        previous = Some((index, p));
        if let Some(cursor) = hover {
            let dx = (cursor.x - p.x).abs();
            if nearest.is_none_or(|(d, _, _, _)| dx < d) {
                nearest = Some((dx, p, ms, age));
            }
        }
    }
    if let Some((dx, p, ms, age)) = nearest
        && dx < 12.
    {
        painter.vline(p.x, area.y_range(), Stroke::new(1_f32, MUTED));
        painter.circle_filled(p, 4., TEXT);
        response.on_hover_text(format!("{ms:+.3} ms   ·   {age:.3} s ago"));
    }
}
