// terminal_rendering.rs - Visualizable impl for VisGraph (zero-dep force-directed rendering)
// Included by terminal.rs - NO use imports, NO #! inner attributes

fn accumulate_repulsion(pos: &[(f32, f32)], k: f32, disp: &mut [(f32, f32)]) {
    let n = pos.len();
    for i in 0..n {
        for j in (i + 1)..n {
            let (dx, dy) = (pos[i].0 - pos[j].0, pos[i].1 - pos[j].1);
            let dist = dx.hypot(dy).max(0.001);
            let force = (k * k) / dist;
            let (fx, fy) = ((dx / dist) * force, (dy / dist) * force);
            disp[i].0 += fx;
            disp[i].1 += fy;
            disp[j].0 -= fx;
            disp[j].1 -= fy;
        }
    }
}

fn accumulate_attraction(pos: &[(f32, f32)], edges: &[(usize, usize)], k: f32, disp: &mut [(f32, f32)]) {
    let n = pos.len();
    for &(u, v) in edges {
        if u >= n || v >= n {
            continue;
        }
        let (dx, dy) = (pos[u].0 - pos[v].0, pos[u].1 - pos[v].1);
        let dist = dx.hypot(dy).max(0.001);
        let force = (dist * dist) / k;
        let (fx, fy) = ((dx / dist) * force, (dy / dist) * force);
        disp[u].0 -= fx;
        disp[u].1 -= fy;
        disp[v].0 += fx;
        disp[v].1 += fy;
    }
}

fn layout_force_2d(n: usize, edges: &[(usize, usize)], iterations: usize) -> Vec<(f32, f32)> {
    let mut pos: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let angle = std::f32::consts::TAU * (i as f32) / (n.max(1) as f32);
            (0.5 + 0.38 * angle.cos(), 0.5 + 0.38 * angle.sin())
        })
        .collect();
    let k = (1.0 / (n.max(1) as f32)).sqrt().max(0.05);
    let iters = iterations.min(60);
    for step in 0..iters {
        let temp = 0.1 * (1.0 - (step as f32) / (iters.max(1) as f32));
        let mut disp = vec![(0.0_f32, 0.0_f32); n];
        accumulate_repulsion(&pos, k, &mut disp);
        accumulate_attraction(&pos, edges, k, &mut disp);
        for i in 0..n {
            let d = disp[i].0.hypot(disp[i].1).max(0.001);
            let mv = d.min(temp);
            pos[i].0 = (pos[i].0 + (disp[i].0 / d) * mv).clamp(0.04, 0.96);
            pos[i].1 = (pos[i].1 + (disp[i].1 / d) * mv).clamp(0.06, 0.94);
        }
    }
    pos
}

fn plot_edge_line(
    grid: &mut [Vec<char>],
    colors: &mut [Vec<Option<Rgba>>],
    p0: (isize, isize),
    p1: (isize, isize),
    glyph: char,
    edge_c: Rgba,
) {
    let (h, w) = (grid.len(), grid[0].len());
    let steps = (p1.0 - p0.0).abs().max((p1.1 - p0.1).abs()).max(1);
    for s in 1..steps {
        let x = (p0.0 + (p1.0 - p0.0) * s / steps) as usize;
        let y = (p0.1 + (p1.1 - p0.1) * s / steps) as usize;
        if y < h && x < w && grid[y][x] == ' ' {
            grid[y][x] = glyph;
            colors[y][x] = Some(edge_c);
        }
    }
}

fn encode_terminal_grid(grid: &[Vec<char>], colors: &[Vec<Option<Rgba>>], mode: TerminalMode) -> String {
    let (h, w) = (grid.len(), grid[0].len());
    let mut out = String::with_capacity(w * h + h);
    for y in 0..h {
        for x in 0..w {
            if mode == TerminalMode::AnsiTrueColor {
                if let Some(c) = colors[y][x] {
                    out.push_str(&format!("\x1b[38;2;{};{};{}m{}\x1b[0m", c.r, c.g, c.b, grid[y][x]));
                    continue;
                }
            }
            out.push(grid[y][x]);
        }
        out.push('\n');
    }
    out
}

impl Visualizable for VisGraph {
    fn render_terminal(&self, config: &RenderConfig) -> Result<String> {
        if self.nodes.is_empty() {
            return Ok("(empty graph)\n".to_string());
        }
        let mut indexed: Vec<(usize, f32)> = self.criticality.iter().copied().enumerate().collect();
        indexed.sort_by(|a, b| b.1.total_cmp(&a.1));
        let visible: Vec<usize> = indexed.into_iter().take(config.max_nodes).map(|(i, _)| i).collect();
        let remap: std::collections::HashMap<usize, usize> =
            visible.iter().enumerate().map(|(ni, &oi)| (oi, ni)).collect();
        let local_edges: Vec<(usize, usize)> = self
            .edges
            .iter()
            .filter_map(|&(u, v)| Some((*remap.get(&u)?, *remap.get(&v)?)))
            .collect();

        let (w, h) = ((config.width as usize).clamp(20, 240), (config.height as usize).clamp(8, 80));
        let coords = layout_force_2d(visible.len(), &local_edges, config.iterations);
        let mut grid = vec![vec![' '; w]; h];
        let mut colors: Vec<Vec<Option<Rgba>>> = vec![vec![None; w]; h];
        let edge_glyph = if config.mode == TerminalMode::Ascii { '.' } else { '·' };
        let edge_c = config.theme.edge_color();

        for &(u, v) in &local_edges {
            let p0 = ((coords[u].0 * (w - 1) as f32) as isize, (coords[u].1 * (h - 1) as f32) as isize);
            let p1 = ((coords[v].0 * (w - 1) as f32) as isize, (coords[v].1 * (h - 1) as f32) as isize);
            plot_edge_line(&mut grid, &mut colors, p0, p1, edge_glyph, edge_c);
        }
        for (li, &oi) in visible.iter().enumerate() {
            let (x, y) = ((coords[li].0 * (w - 1) as f32) as usize, (coords[li].1 * (h - 1) as f32) as usize);
            let crit = self.criticality[oi] >= config.critical_threshold;
            let glyph = match (config.mode, crit) {
                (TerminalMode::Ascii, true) => '#',
                (TerminalMode::Ascii, false) => 'o',
                (_, true) => '◆',
                (_, false) => '●',
            };
            let c = if crit { config.theme.critical_color() } else { config.theme.normal_color() };
            if y < h && x < w {
                grid[y][x] = glyph;
                colors[y][x] = Some(c);
            }
        }
        Ok(encode_terminal_grid(&grid, &colors, config.mode))
    }

    fn node_count(&self) -> usize {
        self.nodes.len()
    }
}
