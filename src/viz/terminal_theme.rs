// terminal_theme.rs - Theme colors, node shapes, and config builder methods
// Included by terminal.rs - NO use imports, NO #! inner attributes

impl TerminalTheme {
    /// Get critical node color for this theme
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn critical_color(&self) -> Rgba {
        self.colors()[0]
    }

    /// Get normal node color for this theme
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn normal_color(&self) -> Rgba {
        self.colors()[1]
    }

    /// Get edge color for this theme
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn edge_color(&self) -> Rgba {
        self.colors()[2]
    }

    /// The colors of critical nodes, of normal nodes and of edges.
    fn colors(&self) -> [Rgba; 3] {
        let of = |[r, g, b, a]: [u8; 4]| Rgba::new(r, g, b, a);
        match self {
            // Deep orange, blue
            Self::Default => [
                [255, 87, 34, 255],
                [66, 133, 244, 255],
                [150, 150, 150, 180],
            ],
            // Yellow, white
            Self::HighContrast => [
                [255, 255, 0, 255],
                [255, 255, 255, 255],
                [200, 200, 200, 255],
            ],
            // Red, light blue
            Self::Light => [
                [244, 67, 54, 255],
                [33, 150, 243, 255],
                [100, 100, 100, 180],
            ],
            // Orange, blue (Okabe-Ito)
            Self::ColorblindSafe => [
                [230, 159, 0, 255],
                [0, 114, 178, 255],
                [150, 150, 150, 180],
            ],
        }
        .map(of)
    }
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            width: 80,
            height: 24,
            theme: TerminalTheme::Default,
            mode: TerminalMode::UnicodeHalfBlock,
            iterations: 100,
            critical_threshold: 0.1,
            max_nodes: 50, // Semantic zooming: limit for readability
        }
    }
}

impl batuta_common::display::WithDimensions for RenderConfig {
    fn set_dimensions(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }
}
