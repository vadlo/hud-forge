//! HUD assets: colour schemes, fonts and VTF/VMT textures.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Color32, ColorImage, Context, FontData, FontDefinitions, FontFamily, FontId, TextureHandle, TextureOptions};

use crate::model::normalize_lexically;
use crate::vdf::{Block, Document, Item};

#[derive(Debug, Clone)]
pub struct FontDef {
    pub family: String,
    pub tall: f32,
    pub drop_shadow: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontSet {
    pub label: String,
    pub path: PathBuf,
}

pub struct Assets {
    pub root: PathBuf,
    colors: HashMap<String, Color32>,
    named_colors: HashMap<String, String>,
    pub font_defs: BTreeMap<String, FontDef>,
    font_families: HashMap<String, FontFamily>,
    pub font_sets: Vec<FontSet>,
    pub active_font_set: Option<PathBuf>,
    pub warnings: Vec<String>,
    textures: HashMap<String, Option<TextureHandle>>,
}

impl Assets {
    pub fn load(root: &Path, ctx: &Context) -> Self {
        let mut assets = Assets {
            root: root.to_path_buf(),
            colors: HashMap::new(),
            named_colors: HashMap::new(),
            font_defs: BTreeMap::new(),
            font_families: HashMap::new(),
            font_sets: Vec::new(),
            active_font_set: None,
            warnings: Vec::new(),
            textures: HashMap::new(),
        };
        assets.load_colors();
        assets.discover_font_sets();
        let default_set = assets
            .font_sets
            .iter()
            .find(|set| {
                set.path
                    .file_name()
                    .map(|name| name.eq_ignore_ascii_case("fonts_scheme.res"))
                    .unwrap_or(false)
            })
            .or_else(|| assets.font_sets.first())
            .cloned();
        if let Some(set) = default_set {
            assets.active_font_set = Some(set.path.clone());
        }
        assets.load_fonts(ctx);
        assets
    }

    pub fn set_font_set(&mut self, ctx: &Context, path: PathBuf) {
        self.active_font_set = Some(path);
        self.font_defs.clear();
        self.font_families.clear();
        self.load_fonts(ctx);
    }

    pub fn clear_texture_cache(&mut self) {
        self.textures.clear();
    }

    // ------------------------------------------------------------------
    // Colours
    // ------------------------------------------------------------------

    fn load_colors(&mut self) {
        let clientscheme = self.root.join("resource/clientscheme.res");
        let mut visited = HashSet::new();
        if clientscheme.is_file() {
            self.collect_colors(&clientscheme, &mut visited);
        }
        if self.colors.is_empty() {
            let scheme = self.root.join("resource/scheme/colors_scheme.res");
            if scheme.is_file() {
                self.collect_colors(&scheme, &mut visited);
            }
        }
        // Last resort: scan scheme files.
        if self.colors.is_empty() {
            let dir = self.root.join("resource/scheme");
            if dir.is_dir() {
                let mut files: Vec<PathBuf> = walkdir::WalkDir::new(dir)
                    .follow_links(false)
                    .into_iter()
                    .filter_map(|entry| entry.ok())
                    .filter(|entry| entry.file_type().is_file())
                    .map(|entry| entry.path().to_path_buf())
                    .collect();
                files.sort();
                for file in files {
                    self.collect_colors(&file, &mut visited);
                }
            }
        }
    }

    fn collect_colors(&mut self, path: &Path, visited: &mut HashSet<PathBuf>) {
        let path = normalize_lexically(path);
        if !visited.insert(path.clone()) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(doc) = Document::parse(&text) else {
            return;
        };
        let base = path.parent().unwrap_or(&self.root).to_path_buf();
        self.collect_colors_items(&doc.items, &base, visited);
    }

    fn collect_colors_items(
        &mut self,
        items: &[Item],
        base: &Path,
        visited: &mut HashSet<PathBuf>,
    ) {
        for item in items {
            match item {
                Item::Directive(directive) => {
                    if matches!(
                        directive.name.to_ascii_lowercase().as_str(),
                        "base" | "include" | "insert"
                    ) {
                        let include = resolve_path(&self.root, base, &directive.arg);
                        if include.is_file() {
                            self.collect_colors(&include, visited);
                        }
                    }
                }
                Item::Block(block) => {
                    if block.name.eq_ignore_ascii_case("Colors") {
                        for pair in block.pairs() {
                            if let Some(color) = parse_color_literal(&pair.value) {
                                self.colors
                                    .insert(pair.key.to_ascii_lowercase(), color);
                            } else {
                                // Keep named references, resolve lazily.
                                self.colors.insert(
                                    pair.key.to_ascii_lowercase(),
                                    Color32::TRANSPARENT,
                                );
                                self.named_colors.insert(
                                    pair.key.to_ascii_lowercase(),
                                    pair.value.clone(),
                                );
                            }
                        }
                    } else {
                        self.collect_colors_items(&block.items, base, visited);
                    }
                }
                _ => {}
            }
        }
    }

    pub fn color(&self, value: &str) -> Option<Color32> {
        let mut current = value.trim().to_string();
        for _ in 0..10 {
            if let Some(color) = parse_color_literal(&current) {
                return Some(color);
            }
            let key = current.to_ascii_lowercase();
            if let Some(next) = self.named_colors.get(&key) {
                current = next.clone();
                continue;
            }
            if let Some(next) = self
                .colors
                .get(&key)
                .filter(|color| **color != Color32::TRANSPARENT)
            {
                return Some(*next);
            }
            return None;
        }
        None
    }

    // ------------------------------------------------------------------
    // Fonts
    // ------------------------------------------------------------------

    fn discover_font_sets(&mut self) {
        let dir = self
            .root
            .join("resource/scheme/fonts/fonts_customization");
        let mut sets = Vec::new();
        let mut files: Vec<PathBuf> = if dir.is_dir() {
            std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .map(|ext| ext.eq_ignore_ascii_case("res"))
                        .unwrap_or(false)
                })
                .collect()
        } else {
            Vec::new()
        };
        files.sort();
        for path in files {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.eq_ignore_ascii_case("font_paths.res") {
                continue;
            }
            let label = name
                .trim_start_matches("fonts_")
                .trim_end_matches(".res")
                .replace('_', " ");
            sets.push(FontSet {
                label: if label.is_empty() {
                    name.clone()
                } else {
                    label
                },
                path,
            });
        }
        self.font_sets = sets;
    }

    fn load_fonts(&mut self, ctx: &Context) {
        let mut definitions = FontDefinitions::default();
        let custom_fonts = self.load_custom_font_paths();

        for (family_name, relative) in &custom_fonts {
            let path = resolve_path(&self.root, &self.root, relative);
            let path = if path.is_file() {
                path
            } else {
                self.root.join(relative)
            };
            let Ok(bytes) = std::fs::read(&path) else {
                self.warnings
                    .push(format!("шрифт не найден: {}", path.display()));
                continue;
            };
            let key = format!("hud:{family_name}");
            definitions
                .font_data
                .insert(key.clone(), FontData::from_owned(bytes));
            let fallback = definitions
                .families
                .get(&FontFamily::Proportional)
                .cloned()
                .unwrap_or_default();
            let mut list = vec![key.clone()];
            list.extend(fallback);
            let family = FontFamily::Name(Arc::from(family_name.as_str()));
            definitions.families.insert(family.clone(), list);
            self.font_families
                .insert(family_name.to_ascii_lowercase(), family);
        }

        if let Some(set) = self.active_font_set.clone() {
            self.load_font_definitions(&set);
        }
        if self.font_defs.is_empty() {
            self.warnings
                .push("не найдено определение шрифтов HUD".to_string());
        }
        ctx.set_fonts(definitions);
    }

    fn load_custom_font_paths(&self) -> Vec<(String, String)> {
        let path = self
            .root
            .join("resource/scheme/fonts/fonts_customization/font_paths.res");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        let Ok(doc) = Document::parse(&text) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        fn walk(block: &Block, out: &mut Vec<(String, String)>) {
            for child in block.blocks() {
                let font = child.get("Font").or_else(|| child.get("font"));
                let name = child.get("name").or_else(|| child.get("Name"));
                if let (Some(font), Some(name)) = (font, name) {
                    out.push((name.to_string(), font.to_string()));
                } else {
                    walk(child, out);
                }
            }
        }
        for block in doc.blocks() {
            walk(block, &mut out);
        }
        out
    }

    fn load_font_definitions(&mut self, path: &Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let Ok(doc) = Document::parse(&text) else {
            return;
        };
        fn collect(block: &Block, out: &mut BTreeMap<String, FontDef>) {
            for child in block.blocks() {
                if child.name.eq_ignore_ascii_case("Fonts") {
                    for font in child.blocks() {
                        let definition = font
                            .block("1")
                            .or_else(|| font.blocks().next())
                            .unwrap_or(font);
                        let family = definition
                            .get("name")
                            .or_else(|| definition.get("Name"))
                            .unwrap_or("Default");
                        let tall = definition
                            .get_f32("Tall")
                            .or_else(|| definition.get_f32("tall"))
                            .unwrap_or_else(|| default_tall(&font.name));
                        let drop_shadow = definition
                            .get_bool("dropshadow")
                            .or_else(|| definition.get_bool("dropShadow"))
                            .unwrap_or(false);
                        out.insert(
                            font.name.to_ascii_lowercase(),
                            FontDef {
                                family: family.to_string(),
                                tall,
                                drop_shadow,
                            },
                        );
                    }
                } else {
                    collect(child, out);
                }
            }
        }
        let mut defs = BTreeMap::new();
        for block in doc.blocks() {
            collect(block, &mut defs);
        }
        self.font_defs.extend(defs);
    }

    pub fn font_def(&self, name: &str) -> Option<&FontDef> {
        self.font_defs.get(&name.to_ascii_lowercase())
    }

    pub fn font_tall(&self, name: &str) -> f32 {
        self.font_def(name)
            .map(|definition| definition.tall)
            .unwrap_or_else(|| default_tall(name))
    }

    pub fn font_id(&self, name: &str, pixel_scale: f32) -> FontId {
        let definition = self.font_def(name);
        let tall = definition
            .map(|definition| definition.tall)
            .unwrap_or_else(|| default_tall(name));
        let family = definition
            .and_then(|definition| {
                self.font_families
                    .get(&definition.family.to_ascii_lowercase())
            })
            .cloned()
            .unwrap_or(FontFamily::Proportional);
        FontId::new((tall * pixel_scale).max(1.0), family)
    }

    pub fn font_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.font_defs.keys().cloned().collect();
        names.sort();
        names
    }

    // ------------------------------------------------------------------
    // Textures
    // ------------------------------------------------------------------

    pub fn texture(&mut self, ctx: &Context, image: &str) -> Option<TextureHandle> {
        let key = image.trim().to_string();
        if key.is_empty() {
            return None;
        }
        if let Some(cached) = self.textures.get(&key) {
            return cached.clone();
        }
        let loaded = self.load_texture(ctx, &key);
        self.textures.insert(key, loaded.clone());
        loaded
    }

    fn load_texture(&mut self, ctx: &Context, image: &str) -> Option<TextureHandle> {
        let (path, kind) = self.find_material(image)?;
        if kind == MaterialKind::Vmt {
            let text = std::fs::read_to_string(&path).ok()?;
            let doc = Document::parse(&text).ok()?;
            let block = doc.blocks().next()?;
            let base = block
                .get("$basetexture")
                .or_else(|| block.get("$BaseTexture"))?;
            let base = base.replace('\\', "/");
            let vtf = self
                .root
                .join("materials")
                .join(format!("{}.vtf", base.trim_end_matches(".vtf")));
            if !vtf.is_file() {
                return None;
            }
            return self.load_vtf_texture(ctx, &vtf, image);
        }
        self.load_vtf_texture(ctx, &path, image)
    }

    fn load_vtf_texture(
        &mut self,
        ctx: &Context,
        path: &Path,
        cache_key: &str,
    ) -> Option<TextureHandle> {
        let bytes = std::fs::read(path).ok()?;
        let image = decode_vtf(&bytes)?;
        Some(ctx.load_texture(
            format!("hud-forge:{cache_key}"),
            image,
            TextureOptions::LINEAR,
        ))
    }

    fn find_material(&self, image: &str) -> Option<(PathBuf, MaterialKind)> {
        let cleaned = image.trim().replace('\\', "/");
        let cleaned = cleaned.trim_start_matches('/');
        let mut variants = vec![cleaned.to_string()];
        let mut rest = cleaned;
        while let Some(stripped) = rest.strip_prefix("../") {
            variants.push(stripped.to_string());
            rest = stripped;
        }
        // Material names sometimes use a leading "materials/" already.
        if let Some(stripped) = cleaned.strip_prefix("materials/") {
            variants.push(stripped.to_string());
        }
        for variant in variants {
            let trimmed = variant.trim_end_matches(".vtf").trim_end_matches(".vmt");
            let vtf = self.root.join("materials").join(format!("{trimmed}.vtf"));
            if vtf.is_file() {
                return Some((vtf, MaterialKind::Vtf));
            }
            let vmt = self.root.join("materials").join(format!("{trimmed}.vmt"));
            if vmt.is_file() {
                return Some((vmt, MaterialKind::Vmt));
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MaterialKind {
    Vtf,
    Vmt,
}

fn parse_color_literal(value: &str) -> Option<Color32> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(hex) = text.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some(Color32::from_rgb(r, g, b));
        }
        if hex.len() == 8 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            return Some(Color32::from_rgba_unmultiplied(r, g, b, a));
        }
    }
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() < 3 {
        return None;
    }
    let r = parts[0].parse::<f32>().ok()?;
    let g = parts[1].parse::<f32>().ok()?;
    let b = parts[2].parse::<f32>().ok()?;
    let a = parts
        .get(3)
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(255.0);
    let convert = |value: f32| {
        let value = if value <= 1.0 && value >= 0.0 {
            value * 255.0
        } else {
            value
        };
        value.clamp(0.0, 255.0) as u8
    };
    Some(Color32::from_rgba_unmultiplied(
        convert(r),
        convert(g),
        convert(b),
        convert(a),
    ))
}

fn default_tall(name: &str) -> f32 {
    let digits: String = name
        .chars()
        .rev()
        .take_while(|character| character.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse::<f32>().unwrap_or(14.0).max(1.0)
}

fn resolve_path(root: &Path, base: &Path, arg: &str) -> PathBuf {
    let arg = arg.trim().trim_matches('"').replace('\\', "/");
    let candidate = Path::new(&arg);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        base.join(candidate)
    };
    let joined = normalize_lexically(&joined);
    if joined.is_file() {
        return joined;
    }
    normalize_lexically(&root.join(candidate))
}

// ---------------------------------------------------------------------------
// Demo text
// ---------------------------------------------------------------------------

pub fn sample_label(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    if text.starts_with('#') {
        return humanize_localization(text);
    }
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '%' {
            if let Some(end) = chars[index + 1..].iter().position(|c| *c == '%') {
                let end = index + 1 + end;
                let token: String = chars[index + 1..end].iter().collect();
                out.push_str(sample_token(&token));
                index = end + 1;
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn sample_token(token: &str) -> &'static str {
    let token = token.trim().to_ascii_lowercase();
    match token.as_str() {
        "health" | "playerhealth" | "maxhealth" => "150",
        "ammo" | "ammoinclip" | "clip" => "6",
        "ammoinreserve" | "reserve" => "24",
        "ubercharge" | "charge" | "mediccharge" | "chargeamount" => "75%",
        "name" | "playername" | "targetname" | "killername" => "Player",
        "redteamname" => "RED",
        "blueteamname" => "BLU",
        "redteamscore" | "redscore" => "2",
        "blueteamscore" | "bluescore" => "1",
        "redcount" | "redteamplayercount" => "6",
        "bluecount" | "blueteamplayercount" => "6",
        "time" | "countdowntime" | "servertimeleft" | "victorytime" | "stopwatchlabel" => "5:00",
        "damage" => "42",
        "kills" => "12",
        "deaths" => "3",
        "assists" => "4",
        "score" => "42",
        "mapname" | "map_name" => "cp_badlands",
        "class" | "player_class" => "Soldier",
        "killstreak" => "5",
        "wave_count" => "3",
        "credits" => "120",
        "ping" => "25",
        _ => "42",
    }
}

fn humanize_localization(text: &str) -> String {
    let raw = text.trim_start_matches('#');
    let lower = raw.to_ascii_lowercase();
    if lower.contains("respawntime") {
        return "5".to_string();
    }
    if lower.contains("mapname") {
        return "cp_badlands".to_string();
    }
    let raw = raw
        .strip_prefix("TF_")
        .or_else(|| raw.strip_prefix("tf_"))
        .unwrap_or(raw);
    let mut words: Vec<String> = raw
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut word = String::new();
                    word.extend(first.to_uppercase());
                    word.push_str(chars.as_str());
                    word
                }
                None => String::new(),
            }
        })
        .collect();
    if words.len() > 4 {
        words.truncate(4);
    }
    words.join(" ")
}

// ---------------------------------------------------------------------------
// VTF decoding
// ---------------------------------------------------------------------------

pub fn decode_vtf(bytes: &[u8]) -> Option<ColorImage> {
    if bytes.len() < 80 || &bytes[0..4] != b"VTF\0" {
        return None;
    }
    let read_u16 = |offset: usize| -> Option<u16> {
        bytes
            .get(offset..offset + 2)
            .map(|slice| u16::from_le_bytes([slice[0], slice[1]]))
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        bytes.get(offset..offset + 4).map(|slice| {
            u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
        })
    };
    let header_size = read_u32(12)? as usize;
    let width = read_u16(16)? as usize;
    let height = read_u16(18)? as usize;
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return None;
    }
    let flags = read_u32(20)?;
    let frames = (read_u16(24)? as usize).max(1);
    let format = read_u32(52)?;
    let mip_count = (*bytes.get(56)? as usize).max(1);
    let faces = if flags & 0x0000_4000 != 0 { 6 } else { 1 };

    let mut offset = header_size;
    for mip in 1..mip_count {
        let mip_width = (width >> mip).max(1);
        let mip_height = (height >> mip).max(1);
        offset += mip_size(format, mip_width, mip_height)? * frames * faces;
    }
    let data_size = mip_size(format, width, height)?;
    let data = bytes.get(offset..offset + data_size)?;
    decode_image(format, data, width, height)
}

fn mip_size(format: u32, width: usize, height: usize) -> Option<usize> {
    let pixels = width * height;
    let size = match format {
        0 | 1 | 11 | 12 => pixels * 4,
        2 | 3 => pixels * 3,
        4 => pixels * 2,
        5 | 8 => pixels,
        6 => pixels * 2,
        13 => width.div_ceil(4) * height.div_ceil(4) * 8,
        14 | 15 => width.div_ceil(4) * height.div_ceil(4) * 16,
        _ => return None,
    };
    Some(size)
}

fn decode_image(format: u32, data: &[u8], width: usize, height: usize) -> Option<ColorImage> {
    let mut pixels = vec![Color32::TRANSPARENT; width * height];
    match format {
        0 => {
            for index in 0..width * height {
                let p = index * 4;
                pixels[index] = Color32::from_rgba_unmultiplied(
                    data[p], data[p + 1], data[p + 2], data[p + 3],
                );
            }
        }
        1 => {
            for index in 0..width * height {
                let p = index * 4;
                pixels[index] = Color32::from_rgba_unmultiplied(
                    data[p + 3], data[p + 2], data[p + 1], data[p],
                );
            }
        }
        11 => {
            for index in 0..width * height {
                let p = index * 4;
                pixels[index] = Color32::from_rgba_unmultiplied(
                    data[p + 1], data[p + 2], data[p + 3], data[p],
                );
            }
        }
        12 => {
            for index in 0..width * height {
                let p = index * 4;
                pixels[index] = Color32::from_rgba_unmultiplied(
                    data[p + 2], data[p + 1], data[p], data[p + 3],
                );
            }
        }
        2 => {
            for index in 0..width * height {
                let p = index * 3;
                pixels[index] =
                    Color32::from_rgb(data[p], data[p + 1], data[p + 2]);
            }
        }
        3 => {
            for index in 0..width * height {
                let p = index * 3;
                pixels[index] =
                    Color32::from_rgb(data[p + 2], data[p + 1], data[p]);
            }
        }
        13 => decode_dxt(data, width, height, DxtKind::Dxt1, &mut pixels)?,
        14 => decode_dxt(data, width, height, DxtKind::Dxt3, &mut pixels)?,
        15 => decode_dxt(data, width, height, DxtKind::Dxt5, &mut pixels)?,
        _ => return None,
    }
    Some(ColorImage {
        size: [width, height],
        pixels,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DxtKind {
    Dxt1,
    Dxt3,
    Dxt5,
}

fn decode_dxt(
    data: &[u8],
    width: usize,
    height: usize,
    kind: DxtKind,
    pixels: &mut [Color32],
) -> Option<()> {
    let block_size = if kind == DxtKind::Dxt1 { 8 } else { 16 };
    let blocks_x = width.div_ceil(4);
    let blocks_y = height.div_ceil(4);
    let mut offset = 0usize;
    for block_y in 0..blocks_y {
        for block_x in 0..blocks_x {
            let block = data.get(offset..offset + block_size)?;
            offset += block_size;
            let mut alpha = [255u8; 16];
            let color_offset = match kind {
                DxtKind::Dxt1 => 0,
                DxtKind::Dxt3 => {
                    let bits = u64::from_le_bytes([
                        block[0], block[1], block[2], block[3], block[4], block[5],
                        block[6], block[7],
                    ]);
                    for index in 0..16 {
                        alpha[index] = (((bits >> (index * 4)) & 0xF) as u8) * 17;
                    }
                    8
                }
                DxtKind::Dxt5 => {
                    let a0 = block[0];
                    let a1 = block[1];
                    let mut bits = 0u64;
                    for index in 0..6 {
                        bits |= (block[2 + index] as u64) << (index * 8);
                    }
                    let mut palette = [0u8; 8];
                    palette[0] = a0;
                    palette[1] = a1;
                    if a0 > a1 {
                        for index in 0..6 {
                            let value = ((6 - index) as u16 * a0 as u16
                                + (1 + index) as u16 * a1 as u16)
                                / 7;
                            palette[2 + index] = value as u8;
                        }
                    } else {
                        for index in 0..4 {
                            let value = ((4 - index) as u16 * a0 as u16
                                + (1 + index) as u16 * a1 as u16)
                                / 5;
                            palette[2 + index] = value as u8;
                        }
                        palette[6] = 0;
                        palette[7] = 255;
                    }
                    for index in 0..16 {
                        alpha[index] = palette[((bits >> (index * 3)) & 0x7) as usize];
                    }
                    8
                }
            };
            let c0 = u16::from_le_bytes([
                block[color_offset],
                block[color_offset + 1],
            ]);
            let c1 = u16::from_le_bytes([
                block[color_offset + 2],
                block[color_offset + 3],
            ]);
            let bits = u32::from_le_bytes([
                block[color_offset + 4],
                block[color_offset + 5],
                block[color_offset + 6],
                block[color_offset + 7],
            ]);
            let (r0, g0, b0) = rgb565(c0);
            let (r1, g1, b1) = rgb565(c1);
            let mut palette = [Color32::BLACK; 4];
            palette[0] = Color32::from_rgb(r0, g0, b0);
            palette[1] = Color32::from_rgb(r1, g1, b1);
            if c0 > c1 || kind != DxtKind::Dxt1 {
                palette[2] = Color32::from_rgb(
                    ((2 * r0 as u16 + r1 as u16) / 3) as u8,
                    ((2 * g0 as u16 + g1 as u16) / 3) as u8,
                    ((2 * b0 as u16 + b1 as u16) / 3) as u8,
                );
                palette[3] = Color32::from_rgb(
                    ((r0 as u16 + 2 * r1 as u16) / 3) as u8,
                    ((g0 as u16 + 2 * g1 as u16) / 3) as u8,
                    ((b0 as u16 + 2 * b1 as u16) / 3) as u8,
                );
            } else {
                palette[2] = Color32::from_rgb(
                    ((r0 as u16 + r1 as u16) / 2) as u8,
                    ((g0 as u16 + g1 as u16) / 2) as u8,
                    ((b0 as u16 + b1 as u16) / 2) as u8,
                );
                palette[3] = Color32::TRANSPARENT;
            }
            for index in 0..16 {
                let x = block_x * 4 + index % 4;
                let y = block_y * 4 + index / 4;
                if x >= width || y >= height {
                    continue;
                }
                let code = ((bits >> (index * 2)) & 0x3) as usize;
                let color = palette[code];
                pixels[y * width + x] = Color32::from_rgba_unmultiplied(
                    color.r(),
                    color.g(),
                    color.b(),
                    alpha[index],
                );
            }
        }
    }
    Some(())
}

fn rgb565(color: u16) -> (u8, u8, u8) {
    let r = ((color >> 11) & 0x1F) as u32;
    let g = ((color >> 5) & 0x3F) as u32;
    let b = (color & 0x1F) as u32;
    (
        ((r * 255 + 15) / 31) as u8,
        ((g * 255 + 31) / 63) as u8,
        ((b * 255 + 15) / 31) as u8,
    )
}
