//! 実数は倍精度のビット列の 16 進、値無しは `-`。

use std::fmt;
use std::path::PathBuf;

/// 注文ごとの取り数の行の数 (取り数 1・2・3)。`hand.rs` の `JOUTORI_MAX` と同じ値。
const JOUTORI_PER_ORDER: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct LoadError {
    pub file: String,
    pub line: usize,
    pub message: String,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.line, self.message)
    }
}

impl std::error::Error for LoadError {}

pub fn data_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("data")
        .join(relative)
}

pub fn read_file(path: &std::path::Path) -> Result<String, LoadError> {
    std::fs::read_to_string(path).map_err(|error| LoadError {
        file: path.display().to_string(),
        line: 0,
        message: format!("ファイルを読めません ({error})"),
    })
}

pub fn parse_real_bits(token: &str) -> Result<f64, String> {
    u64::from_str_radix(token, 16)
        .map(f64::from_bits)
        .map_err(|_| format!("`{token}` を倍精度のビット列 (16 進) として読めません"))
}

fn parse_int(token: &str) -> Result<i64, String> {
    token
        .parse()
        .map_err(|_| format!("`{token}` を整数として読めません"))
}

pub fn parse_index(token: &str) -> Result<usize, String> {
    token
        .parse()
        .map_err(|_| format!("`{token}` を 0 以上の整数として読めません"))
}

fn parse_mask(token: &str) -> Result<u64, String> {
    token
        .parse()
        .map_err(|_| format!("`{token}` を集合のビット列 (10 進) として読めません"))
}

fn parse_flag(token: &str) -> Result<bool, String> {
    match token {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(format!("`{token}` は 0 でも 1 でもありません")),
    }
}

fn optional<T>(parse: fn(&str) -> Result<T, String>) -> impl Fn(&str) -> Result<Option<T>, String> {
    move |token| {
        if token == "-" {
            Ok(None)
        } else {
            parse(token).map(Some)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub name: String,
    pub products: usize,
    pub orders: usize,
    pub vo_types: usize,
    pub order_of_product: Vec<usize>,
    pub aim_length: Vec<f64>,
    pub aim_thick: Vec<f64>,
    pub thick_tol: Vec<f64>,
    pub gravity: Vec<f64>,
    pub heat_shrink: Vec<f64>,
    pub spare_length: Vec<f64>,
    pub blade: Vec<f64>,
    pub length_lo: Vec<f64>,
    pub length_up: Vec<f64>,
    pub weight_up: Vec<f64>,
    pub usp_length_min: Vec<f64>,
    pub alloy: Vec<usize>,
    pub width_lo: Vec<i64>,
    pub width_up: Vec<i64>,
    pub hot_width_lo: Vec<i64>,
    pub hot_width_up: Vec<i64>,
    pub face_cut: Vec<i64>,
    pub demand: Vec<i64>,
    pub one_sp: Vec<bool>,
    pub enter_side_up: Vec<bool>,
    pub cant_sp: Vec<i64>,
    pub cant_usp: Vec<i64>,
    pub cant_slab: Vec<i64>,
    pub align_thick: Vec<Option<f64>>,
    pub align_width: Vec<Option<f64>>,
    pub align_length: Vec<Option<f64>>,
    pub vo_order: Vec<usize>,
    pub vo_joutori: Vec<i64>,
    pub vo_hot_width: Vec<Option<i64>>,
    pub defray_mask: Vec<u64>,
    pub defray_width_lo: Vec<i64>,
    pub defray_width_up: Vec<i64>,
    pub defray_length_max: Vec<f64>,
    pub defray_weight_max: Vec<f64>,
    pub defray_sp_length_min: Vec<Option<f64>>,
    pub usplen_mask: Vec<u64>,
    pub usplen_width_lo: Vec<i64>,
    pub usplen_width_up: Vec<i64>,
    pub usplen_normal: Vec<i64>,
    pub usplen_single: Vec<i64>,
    pub furnace_thick_lo: Vec<i64>,
    pub furnace_thick_up: Vec<i64>,
    pub furnace_width_lo: Vec<i64>,
    pub furnace_width_up: Vec<i64>,
    pub furnace_length_lo: Vec<i64>,
    pub furnace_length_up: Vec<i64>,
    pub furnace_weight_up: Vec<f64>,
    pub count_alloys: Vec<Option<u64>>,
    pub count_width_lo: Vec<Option<i64>>,
    pub count_width_up: Vec<Option<i64>>,
    pub count_limit: Vec<i64>,
    /// 初期の分割。段ごと (製品→VP・VP→SP・SP→USP・USP→スラブ) に、ブロックごとの要素の並び。
    pub partition: [Vec<Vec<usize>>; 4],
    pub unit: f64,
}

impl Instance {
    /// 評価器が前提にする形の外なら、その理由を返す。この形の外では、仕様と評価器の答えが食い違う (仕様が評価できない場合を含む)。
    ///
    /// 最初に取り数の表の並びを確かめる。後の検査は、取り数の行を位置から注文へ割るので、この並びを前提にする。
    ///
    /// - 取り数の表が、注文ごとに取り数 1・2・3 の 3 行がこの順に並ぶ形でない。評価器は行を位置で引くので、仕様と違う行を引く。
    /// - 幅の対応がある (注文, 注文) の対で、取り数の行の熱間の幅が無い。そのスラブの熱間の幅が無くなり、仕様は、
    ///   USP の製品の数を体積 0 で割って評価できない。評価器は実行可能と答える。
    /// - 同じ SP・USP・スラブに載せられない注文の対の表 (`cant_sp`・`cant_usp`・`cant_slab`) に、0 でも 1 でもないセルがある。
    ///   仕様は上三角の和が 0 を超えるかで判定し、評価器は正のセルが 1 つあれば止めるので、正と負が打ち消し合うと答えが分かれる。
    /// - 同じ表で、対が下三角 (行が後の注文) にだけある。仕様は上三角 (行が先の注文) だけを読み、評価器は両方を読む。
    #[must_use]
    pub fn unsupported_shape(&self) -> Option<String> {
        let orders = self.orders;
        let per_order = JOUTORI_PER_ORDER;
        let rows_in_order = self.vo_types == orders * per_order
            && self.vo_order.len() == self.vo_types
            && self.vo_joutori.len() == self.vo_types
            && (0..self.vo_types).all(|vo| {
                self.vo_order[vo] == vo / per_order
                    && self.vo_joutori[vo] == (vo % per_order) as i64 + 1
            });
        if !rows_in_order {
            return Some(
                "取り数の表は、注文ごとに取り数 1・2・3 の 3 行が、この順に並ぶ形だけ (vo_types・vo_order・vo_joutori がその形でない)"
                    .to_owned(),
            );
        }
        for vo in 0..self.vo_types {
            for order in 0..orders {
                let aligned = self.align_width[vo / per_order * orders + order].is_some();
                if aligned && self.vo_hot_width[vo * orders + order].is_none() {
                    return Some(format!(
                        "取り数の行 {vo} の熱間の幅 vo_hot_width が、幅の対応のある注文 {order} の列で無い"
                    ));
                }
            }
        }
        let tables = [
            ("cant_sp", &self.cant_sp),
            ("cant_usp", &self.cant_usp),
            ("cant_slab", &self.cant_slab),
        ];
        for (name, table) in tables {
            for first in 0..orders {
                for later in first + 1..orders {
                    for (row, column) in [(first, later), (later, first)] {
                        let cell = table[row * orders + column];
                        if cell != 0 && cell != 1 {
                            return Some(format!(
                                "{name} のセル {name}[{row}][{column}] が {cell} で、0 でも 1 でもない"
                            ));
                        }
                    }
                    if table[later * orders + first] > 0 && table[first * orders + later] <= 0 {
                        return Some(format!(
                            "{name} の注文 {later} と注文 {first} の対が、下三角 ({name}[{later}][{first}]) にだけある"
                        ));
                    }
                }
            }
        }
        None
    }
}

struct Reader<'a> {
    file: &'a str,
    lines: std::iter::Enumerate<std::str::Lines<'a>>,
    line: usize,
}

impl<'a> Reader<'a> {
    fn fail(&self, message: String) -> LoadError {
        LoadError {
            file: self.file.to_owned(),
            line: self.line,
            message,
        }
    }

    /// 次の空でない行の、名前が `tag` の項目の値の並び。空の行は読み飛ばす。
    fn values(&mut self, tag: &str) -> Result<Vec<&'a str>, LoadError> {
        let (index, tokens) = loop {
            let Some((index, text)) = self.lines.next() else {
                return Err(self.fail(format!(
                    "ファイルが途中で終わっています (項目 `{tag}` が要ります)"
                )));
            };
            let tokens: Vec<&str> = text.split_ascii_whitespace().collect();
            if !tokens.is_empty() {
                break (index, tokens);
            }
        };
        self.line = index + 1;
        match tokens.split_first() {
            Some((&found, values)) if found == tag => Ok(values.to_vec()),
            Some((&found, _)) => {
                Err(self.fail(format!("項目 `{tag}` が要るところに `{found}` があります")))
            }
            None => unreachable!("空でない行を選んだ"),
        }
    }

    fn parse_each<T>(
        &self,
        tag: &str,
        tokens: &[&str],
        parse: impl Fn(&str) -> Result<T, String>,
    ) -> Result<Vec<T>, LoadError> {
        tokens
            .iter()
            .enumerate()
            .map(|(position, token)| {
                parse(token).map_err(|why| {
                    self.fail(format!("項目 `{tag}` の {} 番目の値: {why}", position + 1))
                })
            })
            .collect()
    }

    fn column<T>(
        &mut self,
        tag: &str,
        count: usize,
        parse: impl Fn(&str) -> Result<T, String>,
    ) -> Result<Vec<T>, LoadError> {
        let tokens = self.values(tag)?;
        if tokens.len() != count {
            return Err(self.fail(format!(
                "項目 `{tag}` は値が {count} 個要りますが、{} 個あります",
                tokens.len()
            )));
        }
        self.parse_each(tag, &tokens, parse)
    }

    fn count(&mut self, tag: &str) -> Result<usize, LoadError> {
        let values = self.column(tag, 1, parse_index)?;
        Ok(values[0])
    }

    fn partition(
        &mut self,
        tag: &str,
        blocks: usize,
        elements: usize,
    ) -> Result<Vec<Vec<usize>>, LoadError> {
        let tokens = self.values(tag)?;
        let numbers = self.parse_each(tag, &tokens, parse_index)?;
        let mut rest = numbers.iter().copied();
        let mut result = Vec::with_capacity(blocks);
        for block in 0..blocks {
            let Some(size) = rest.next() else {
                return Err(self.fail(format!(
                    "項目 `{tag}` はブロック {block} の要素の数が無いまま終わっています"
                )));
            };
            let members: Vec<usize> = rest.by_ref().take(size).collect();
            if members.len() != size {
                return Err(self.fail(format!(
                    "項目 `{tag}` のブロック {block} は要素が {size} 個要りますが、{} 個で終わっています",
                    members.len()
                )));
            }
            if let Some(bad) = members.iter().find(|&&element| element >= elements) {
                return Err(self.fail(format!(
                    "項目 `{tag}` のブロック {block} の要素 {bad} が範囲外です (要素は {elements} 個)"
                )));
            }
            result.push(members);
        }
        if rest.next().is_some() {
            return Err(self.fail(format!(
                "項目 `{tag}` に、ブロックの数を超えて値が続いています"
            )));
        }
        Ok(result)
    }
}

pub fn parse(file: &str, name: &str, text: &str) -> Result<Instance, LoadError> {
    let mut reader = Reader {
        file,
        lines: text.lines().enumerate(),
        line: 0,
    };
    let r = &mut reader;
    let sizes = r.column("sizes", 3, parse_index)?;
    let (products, orders, vo_types) = (sizes[0], sizes[1], sizes[2]);
    let blocks = products + 1;
    let order_of_product = r.column("order_of_product", products, parse_index)?;
    let aim_length = r.column("aim_length", orders, parse_real_bits)?;
    let aim_thick = r.column("aim_thick", orders, parse_real_bits)?;
    let thick_tol = r.column("thick_tol", orders, parse_real_bits)?;
    let gravity = r.column("gravity", orders, parse_real_bits)?;
    let heat_shrink = r.column("heat_shrink", orders, parse_real_bits)?;
    let spare_length = r.column("spare_length", orders, parse_real_bits)?;
    let blade = r.column("blade", orders, parse_real_bits)?;
    let length_lo = r.column("length_lo", orders, parse_real_bits)?;
    let length_up = r.column("length_up", orders, parse_real_bits)?;
    let weight_up = r.column("weight_up", orders, parse_real_bits)?;
    let usp_length_min = r.column("usp_length_min", orders, parse_real_bits)?;
    let alloy = r.column("alloy", orders, parse_index)?;
    let width_lo = r.column("width_lo", orders, parse_int)?;
    let width_up = r.column("width_up", orders, parse_int)?;
    let hot_width_lo = r.column("hot_width_lo", orders, parse_int)?;
    let hot_width_up = r.column("hot_width_up", orders, parse_int)?;
    let face_cut = r.column("face_cut", orders, parse_int)?;
    let demand = r.column("demand", orders, parse_int)?;
    let one_sp = r.column("one_sp", orders, parse_flag)?;
    let enter_side_up = r.column("enter_side_up", orders, parse_flag)?;
    let square = orders * orders;
    let cant_sp = r.column("cant_sp", square, parse_int)?;
    let cant_usp = r.column("cant_usp", square, parse_int)?;
    let cant_slab = r.column("cant_slab", square, parse_int)?;
    let align_thick = r.column("align_thick", square, optional(parse_real_bits))?;
    let align_width = r.column("align_width", square, optional(parse_real_bits))?;
    let align_length = r.column("align_length", square, optional(parse_real_bits))?;
    let vo_order = r.column("vo_order", vo_types, parse_index)?;
    let vo_joutori = r.column("vo_joutori", vo_types, parse_int)?;
    let vo_hot_width = r.column("vo_hot_width", vo_types * orders, optional(parse_int))?;
    let defray = r.count("defray")?;
    let defray_mask = r.column("defray_mask", defray, parse_mask)?;
    let defray_width_lo = r.column("defray_width_lo", defray, parse_int)?;
    let defray_width_up = r.column("defray_width_up", defray, parse_int)?;
    let defray_length_max = r.column("defray_length_max", defray, parse_real_bits)?;
    let defray_weight_max = r.column("defray_weight_max", defray, parse_real_bits)?;
    let defray_sp_length_min = r.column(
        "defray_sp_length_min",
        defray * orders,
        optional(parse_real_bits),
    )?;
    let usplen = r.count("usplen")?;
    let usplen_mask = r.column("usplen_mask", usplen, parse_mask)?;
    let usplen_width_lo = r.column("usplen_width_lo", usplen, parse_int)?;
    let usplen_width_up = r.column("usplen_width_up", usplen, parse_int)?;
    let usplen_normal = r.column("usplen_normal", usplen, parse_int)?;
    let usplen_single = r.column("usplen_single", usplen, parse_int)?;
    let furnace = r.count("furnace")?;
    let furnace_thick_lo = r.column("furnace_thick_lo", furnace, parse_int)?;
    let furnace_thick_up = r.column("furnace_thick_up", furnace, parse_int)?;
    let furnace_width_lo = r.column("furnace_width_lo", furnace, parse_int)?;
    let furnace_width_up = r.column("furnace_width_up", furnace, parse_int)?;
    let furnace_length_lo = r.column("furnace_length_lo", furnace, parse_int)?;
    let furnace_length_up = r.column("furnace_length_up", furnace, parse_int)?;
    let furnace_weight_up = r.column("furnace_weight_up", furnace, parse_real_bits)?;
    let count = r.count("count")?;
    let count_alloys = r.column("count_alloys", count, optional(parse_mask))?;
    let count_width_lo = r.column("count_width_lo", count, optional(parse_int))?;
    let count_width_up = r.column("count_width_up", count, optional(parse_int))?;
    let count_limit = r.column("count_limit", count, parse_int)?;
    let partition = [
        r.partition("products_of_vps", blocks, products)?,
        r.partition("vps_of_sps", blocks, blocks)?,
        r.partition("sps_of_usps", blocks, blocks)?,
        r.partition("usps_of_slabs", blocks, blocks)?,
    ];
    let unit = r.column("unit", 1, parse_real_bits)?[0];
    r.values("end")?;
    Ok(Instance {
        name: name.to_owned(),
        products,
        orders,
        vo_types,
        order_of_product,
        aim_length,
        aim_thick,
        thick_tol,
        gravity,
        heat_shrink,
        spare_length,
        blade,
        length_lo,
        length_up,
        weight_up,
        usp_length_min,
        alloy,
        width_lo,
        width_up,
        hot_width_lo,
        hot_width_up,
        face_cut,
        demand,
        one_sp,
        enter_side_up,
        cant_sp,
        cant_usp,
        cant_slab,
        align_thick,
        align_width,
        align_length,
        vo_order,
        vo_joutori,
        vo_hot_width,
        defray_mask,
        defray_width_lo,
        defray_width_up,
        defray_length_max,
        defray_weight_max,
        defray_sp_length_min,
        usplen_mask,
        usplen_width_lo,
        usplen_width_up,
        usplen_normal,
        usplen_single,
        furnace_thick_lo,
        furnace_thick_up,
        furnace_width_lo,
        furnace_width_up,
        furnace_length_lo,
        furnace_length_up,
        furnace_weight_up,
        count_alloys,
        count_width_lo,
        count_width_up,
        count_limit,
        partition,
        unit,
    })
}

pub fn load(name: &str) -> Result<Instance, LoadError> {
    let path = data_path(&format!("instances/{name}.txt"));
    let text = read_file(&path)?;
    parse(&format!("instances/{name}.txt"), name, &text)
}
