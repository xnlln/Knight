#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    eframe::run_native(
        "Knight Glass | Native Chess Analyzer",
        eframe::NativeOptions {
            viewport: egui_viewport(),
            renderer: eframe::Renderer::Glow,
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(analyzer_ui::AnalyzerApp::new(cc)))),
    )
}

fn egui_viewport() -> eframe::egui::ViewportBuilder {
    eframe::egui::ViewportBuilder::default()
        .with_inner_size([1250.0, 820.0])
        .with_min_inner_size([540.0, 570.0])
        .with_app_id("Knight.NativeChessAnalyzer")
}
