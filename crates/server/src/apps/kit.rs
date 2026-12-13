//! The kit every page gets: `openrustbot.ui`, pieces a bot puts its numbers, tables and charts in (a page, a grid of
//! cards, figures, label and amount lines, a table, bar, line and stacked charts, a funnel, a donut of shares), the pieces a small work
//! app is made of (buttons, tabs, a window over the page, a form made from a table's columns, a table's rows to list,
//! change and move along stages), with the style they are drawn in. Left to itself a
//! bot draws each page from nothing and the result goes by chance: charts whose text grows with their width, one
//! large bar flattening the rest, amounts breaking over two lines. With the kit the pages look alike and keep to the
//! same rules, in the person's light or dark theme.
//!
//! Its style touches only its own classes (`lb-…`) and variables (`--lb-…`), and comes before the page's own, so a
//! page that does not use the kit looks as it did and a page that does can still restyle it. The few words it writes
//! itself (Save, Search, Delete…) are Turkish on a Turkish page and English on any other, and a page can give its own.

/// The script: it sets `UI`, which the helper hands the page as `openrustbot.ui`. Its parts share one scope, in this
/// order: what every part uses (numbers, dates, the kit's own words), the page's frame and controls, the charts, the
/// table and the parts made from the bot's tables, and the parts that read again on their own. It runs after the
/// helper's `T`, which the table parts and `tell` call.
pub const SCRIPT: &str = concat!(
    "const UI=(()=>{\n",
    include_str!("kit/base.js"),
    include_str!("kit/layout.js"),
    include_str!("kit/charts.js"),
    include_str!("kit/data.js"),
    include_str!("kit/live.js"),
    "return {page,grid,card,stat,stats,meter,rows,list,empty,button,tell,toast,tabs,dialog,table,form,records,board,bars,stack,line,funnel,donut,spark,live,number,compact,date,words}})();"
);
/// The style, as one `<style>` element.
pub const STYLE: &str = concat!("<style>", include_str!("kit/base.css"), include_str!("kit/data.css"), include_str!("kit/charts.css"), "</style>");
/// The style's sources, for the tests.
#[cfg(test)]
const CSS: &str = concat!(include_str!("kit/base.css"), include_str!("kit/data.css"), include_str!("kit/charts.css"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neither_part_can_end_the_element_it_sits_in() {
        assert!(!SCRIPT.to_ascii_lowercase().contains("</script"));
        let css = CSS.to_ascii_lowercase();
        assert!(!css.contains("</style") && !css.contains('<'));
    }

    #[test]
    fn it_styles_only_its_own_classes() {
        // Every selector names an `lb-` class, `:root` (for `--lb-` variables only) or sits inside a media rule, so a
        // page's own elements keep their look.
        let css = CSS;
        let mut depth = 0;
        let mut selector = String::new();
        for c in css.chars() {
            match c {
                '{' => {
                    let s = selector.trim();
                    if !s.starts_with('@') {
                        for part in s.split(',') {
                            let part = part.trim();
                            assert!(part.contains(".lb-") || part == ":root", "{part}");
                        }
                    }
                    depth += 1;
                    selector.clear();
                }
                '}' => {
                    depth -= 1;
                    selector.clear();
                }
                ';' => selector.clear(),
                _ => selector.push(c),
            }
        }
        assert_eq!(depth, 0);
    }
}
