# mdBook theme sources

Upstream: https://github.com/rust-lang/mdBook/tree/9ddcdcf233040441a0bdaf983ac30c951f294278/crates/mdbook-html/front-end

Imported from `main` at commit `9ddcdcf233040441a0bdaf983ac30c951f294278`.
The upstream source is licensed under Mozilla Public License 2.0; see LICENSE.

- `assets/variables.css`: adapted from upstream `css/variables.css`, including the five palettes.
- `assets/chrome.css`: extracted menu bar and theme popup sections of upstream `css/chrome.css`.
- `templates/page.hbs`: adapted from upstream `templates/index.hbs`; uses this project's
  PageView, local partials and optional site tree/page outline instead of mdBook's
  chapter loader and renderer context. Fonts, editor, highlighting, search and print
  controls are omitted.
- `assets/main.css`: local shell layout and component styles adapting these upstream UI
  conventions to the site's existing navigation schema and two optional panels.
- `assets/main.js`: local palette switching. Upstream `js/book.js` is not loaded because
  it also processes content/code blocks.
- `assets/panels.js`: local navigation and outline behavior.

No upstream font files, font stylesheets, editor, searcher or highlighting libraries
are included. The content stylesheet preserves typography derived from Kodama Project CSS:
https://github.com/kodama-community/kodama-community.github.io/blob/b7c2c87a51631785e60c08818824b984fda5e6bb/publish/index.html

Kodama Project attribution and the GPL-3.0 license are retained for derived portions.
See LICENSE-KODAMA.
