// terminal_rendering.rs - Visualizable impl for VisGraph (zero-dep force-directed rendering)
// Included by terminal.rs - NO use imports, NO #! inner attributes

fn layout_force_2d(
    n: usize,
    edges: &[(usize, usize)],
    iterations: usize,
) -> Vec<(f32, f32)> {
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
        for i in 0..n {
            for j in (i + 1)..n {
                let dx = pos[i].0 - pos[j].0;
                let dy = pos[i].1 - pos[j].1;
                let dist = (dx * dx + dy * dy).sqrt().max(0.001);
                let force = (k * k) / dist;
                let fx = (dx / dist) * force;
                let fy = (dy / dist) * force;
                disp[i].0 += fx;
                disp[i].1 += fy;
                disp[j].0 -= fx;
                disp[j].1 -= fy;
            }
        }
        for &(u, v) in edges {
            if u < n && v < n {
                let dx = pos[u].0 - pos[v].0;
                let dy = pos[u].1 - pos[v].1;
                let dist = (dx * dx + dy * dy).sqrt().max(0.001);
                let force = (dist * dist) / k;
                let fx = (dx / dist) * force;
                let fy = (dy / dist) * force;
                disp[u].0 -= fx;
                disp[u].1 -= fy;
                disp[v].0 += fx;
                disp[v].1 += fy;
            }
        }
        for i in 0..n {
            let d = (disp[i].0 * disp[i].0 + disp[i].1 * disp[i].1).sqrt().max(0.001);
            let mv = d.min(temp);
            pos[i].0 = (pos[i].0 + (disp[i].0 / d) * mv).clamp(0.04, 0.96);
            pos[i].1 = (pos[i].1 + (disp[i].1 / d) * mv).clamp(0.06, 0.94);
        }
    }
    pos
}

impl Visualizable for VisGraph {
    fn render_terminal(&self, config: &RenderConfig) -> Result<String> {
        if self.nodes.is_empty() {
            return Ok("(empty graph)\n".to_string());
        }

        let mut indexed: Vec<(usize, f32)> = self
            .criticality
            .iter()
            .enumerate()
            .map(|(i, &c)| (i, c))
            .collect();
        indexed.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let visible: Vec<usize> = indexed.into_iter().take(config.max_nodes).map(|(i, _)| i).collect();
        let mut remap = std::collections::HashMap::with_capacity(visible.len());
        for (new_i, &old_i) in visible.iter().enumerate() {
            remap.insert(old_i, new_i);
        }
        let local_edges: Vec<(usize, usize)> = self
            .edges
            .iter()
            .filter_map(|&(u, v)| Some((*remap.get(&u)?, *remap.get(&v)?)))
            .collect();

        let w = (config.width as usize).clamp(20, 240);
        let h = (config.height as usize).clamp(8, 80);
        let coords = layout_force_2d(visible.len(), &local_edges, config.iterations);
        let mut grid = vec![vec![' '; w]; h];
        let mut colors: Vec<Vec<Option<Rgba>>> = vec![vec![None; w]; h];
        let edge_c = config.theme.edge_color();

        for &(u, v) in &local_edges {
            let (x0, y0) = ((coords[u].0 * (w - 1) as f32) as isize, (coords[u].1 * (h - 1) as f32) as isize);
            let (x1, y1) = ((coords[v].0 * (w - 1) as f32) as isize, (coords[v].1 * (h - 1) as f32) as isize);
            let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
            for s in 1..steps {
                let x = (x0 + (x1 - x0) * s / steps) as usize;
                let y = (y0 + (y1 - y0) * s / steps) as usize;
                if y < h && x < w && grid[y][x] == ' ' {
                    grid[y][x] = if config.mode == TerminalMode::Ascii { '.' } else { '·' };
                    colors[y][x] = Some(edge_c);
                }
            }
        }

        for (local_i, &old_i) in visible.iter().enumerate() {
            let x = (coords[local_i].0 * (w - 1) as f32) as usize;
            let y = (coords[local_i].1 * (h - 1) as f32) as usize;
            let crit = self.criticality[old_i] >= config.critical_threshold;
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

        let mut out = String::with_capacity(w * h + h);
        for y in 0..h {
            for x in 0..w {
                if config.mode == TerminalMode::AnsiTrueColor {
                    if let Some(c) = colors[y][x] {
                        out.push_str(&format!("\x1b[38;2;{};{};{}m{}\x1b[0m", c.r, c.g, c.b, grid[y][x]));
                        continue;
                    }
                }
                out.push(grid[y][x]);
            }
            out.push('\n');
        }
        Ok(out)
    }

    fn node_count(&self) -> usize {
        self.nodes.len()
    }
}
