// Phase 10b; the shared rich-text renderer.
//
// Messages, statuses and wiki pages come from other (untrusted) group members, so rendering
// is markdown via `marked` followed by a strict `DOMPurify` sanitize. Custom inline tokens
// layer on top:
//   - `[[Page]]` / `[[Page|label]]` → a wiki link the app navigates on click (resolved in 10d)
//   - `:name:`       → a custom emoji (resolved to an image in 10f; shows `:name:` until then)
//   - `![alt](cid:HEX)` → a fileshare embed (image/video/audio, resolved in 10c)
//   - `[label](file:HEX)` / `[label](status:ID)` → an in-app reference the composer's "+" picker
//     inserts: a fileshare file (opens its info pane) or one of this server's status posts.
//
// A wiki page can also be authored in MediaWiki wikitext instead of markdown (`format === "wiki"`).
// That path swaps `marked` for `wikitext.ts`'s converter and keeps the identical sanitize step;
// see `wikitext.ts`, which also owns the token grammar and the token renderers BOTH paths use, so
// the two can't drift into two different surfaces for the sanitizer to police.
//
// SECURITY: the sanitizer does NOT allow <img>/<video>/<audio>/<script>/raw HTML. Custom
// emoji and embeds render as inert <span> placeholders; the resolver (resolveMedia, wired in
// 10c/10f) replaces those placeholders with media elements it builds in code from the group's
// own content-addressed blobs; so untrusted text can never inject a live tag or remote URL.

import { marked, Marked, type TokenizerAndRendererExtension } from "marked";
import DOMPurify from "dompurify";

import {
  EMBED_RE,
  EMOJI_RE,
  MENTION_RE,
  REF_LINK_RE,
  WIKI_LINK_RE,
  embedHtml,
  emojiHtml,
  escAttr,
  escText,
  inlineToHtml,
  mentionHtml,
  refLinkHtml,
  stripMagicWords,
  wikiLinkHtml,
  wikitextToHtml,
} from "./wikitext.ts";
import { extractInfobox, infoboxHtml } from "./infobox.ts";
import { TEXT_EFFECT_RE, parseTextEffect, textEffectHtml } from "./message-effects.ts";

// The token grammar lives in `wikitext.ts` (both renderers need it) but is re-exported here: this
// is the module `refs.ts`'s round-trip tests pin the composer's markers against.
export { EMBED_RE, REF_LINK_RE, WIKI_LINK_RE };
export { parseRedirect, tocDirective } from "./wikitext.ts";

// `[[Page Name]]` / `[[Page Name|label]]` → a clickable wiki link (navigation handled by the app
// via data-wikilink, which always carries the page name, never the label).
const wikiLink: TokenizerAndRendererExtension = {
  name: "wikilink",
  level: "inline",
  start(src) {
    const i = src.indexOf("[[");
    return i < 0 ? undefined : i;
  },
  tokenizer(src) {
    const m = WIKI_LINK_RE.exec(src);
    if (!m) return undefined;
    const page = m[1].trim();
    if (!page) return undefined; // `[[ |label]]` has no target: leave it as literal text
    return { type: "wikilink", raw: m[0], page, text: (m[2] ?? "").trim() || page };
  },
  renderer(token) {
    return wikiLinkHtml(token.page, token.text);
  },
};

// `:name:` → a custom-emoji placeholder. Shows the literal `:name:` until the resolver swaps
// in the image (10f), so an unknown emoji just reads as text.
const emoji: TokenizerAndRendererExtension = {
  name: "emoji",
  level: "inline",
  start(src) {
    const i = src.indexOf(":");
    return i < 0 ? undefined : i;
  },
  tokenizer(src) {
    const m = EMOJI_RE.exec(src);
    if (m) return { type: "emoji", raw: m[0], text: m[1] };
    return undefined;
  },
  renderer(token) {
    return emojiHtml(token.text);
  },
};

// `@[Name]` → a member mention. The bracket form is self-contained (handles names with spaces and
// needs no member list in the renderer); the composer's @-autocomplete inserts it. Renders as a
// highlighted `@Name` chip, with an extra `mention-me` class when it names the local member.
let selfMentionName: string | readonly string[] = "";
const mention: TokenizerAndRendererExtension = {
  name: "mention",
  level: "inline",
  start(src) {
    const i = src.indexOf("@[");
    return i < 0 ? undefined : i;
  },
  tokenizer(src) {
    const m = MENTION_RE.exec(src);
    if (m) return { type: "mention", raw: m[0], text: m[1].trim() };
    return undefined;
  },
  renderer(token) {
    return mentionHtml(token.text, selfMentionName);
  },
};

// `||text||` → a spoiler: rendered blurred/blacked-out until clicked (the app toggles a `revealed`
// class via the data-spoiler hook). The content is escaped plain text (no nested formatting).
// Markdown-path only: in wikitext `||` is the table cell separator.
const spoiler: TokenizerAndRendererExtension = {
  name: "spoiler",
  level: "inline",
  start(src) {
    const i = src.indexOf("||");
    return i < 0 ? undefined : i;
  },
  tokenizer(src) {
    const m = /^\|\|([^\n]+?)\|\|/.exec(src);
    if (m) return { type: "spoiler", raw: m[0], text: m[1] };
    return undefined;
  },
  renderer(token) {
    return `<span class="spoiler" data-spoiler tabindex="0" role="button">${escText(token.text)}</span>`;
  },
};

// `![alt](cid:HEX)` → a fileshare embed placeholder (resolved to media in 10c). Matched ahead
// of marked's own image syntax; plain `![](http…)` falls through and is stripped by sanitize.
const embed: TokenizerAndRendererExtension = {
  name: "embed",
  level: "inline",
  start(src) {
    const i = src.indexOf("![");
    return i < 0 ? undefined : i;
  },
  tokenizer(src) {
    const m = EMBED_RE.exec(src);
    if (m) return { type: "embed", raw: m[0], alt: m[1], cid: m[2] };
    return undefined;
  },
  renderer(token) {
    return embedHtml(token.alt, token.cid);
  },
};

// An explicitly-authored remote markdown image is kept inert until the UI resolver validates the
// protocol and constructs the <img> itself. Raw HTML still cannot create media, preserving the
// sanitizer boundary while allowing `![cat](https://…/cat.gif)` to work.
const remoteEmbed: TokenizerAndRendererExtension = {
  name: "remoteembed",
  level: "inline",
  start(src) {
    const i = src.indexOf("![");
    return i < 0 ? undefined : i;
  },
  tokenizer(src) {
    const m = /^!\[([^\]\n]{0,200})\]\((https?:\/\/[^\s)]+)\)/i.exec(src);
    if (!m) return undefined;
    return { type: "remoteembed", raw: m[0], alt: m[1], url: m[2] };
  },
  renderer(token) {
    return `<span class="embed remote-embed" data-remote-url="${escAttr(token.url)}" data-alt="${escAttr(token.alt)}"></span>`;
  },
};

// `[label](file:HEX)` / `[label](status:ID)` → an in-app reference chip (inserted by the composer's
// "+" picker). Matched ahead of marked's own link syntax so these app-only schemes never reach an
// `<a href>`; the app resolves the target from the data- attribute instead, so a reference can
// only ever address this group's own content. `![alt](cid:…)` is unaffected: the embed extension
// starts at the `!` and consumes the whole thing, and `cid` isn't in this alternation anyway.
const refLink: TokenizerAndRendererExtension = {
  name: "reflink",
  level: "inline",
  start(src) {
    const i = src.indexOf("[");
    return i < 0 ? undefined : i;
  },
  tokenizer(src) {
    const m = REF_LINK_RE.exec(src);
    if (m) return { type: "reflink", raw: m[0], kind: m[2], ref: m[3], text: m[1].trim() };
    return undefined;
  },
  renderer(token) {
    return refLinkHtml(token.kind, token.ref, token.text);
  },
};

// `[fx:shake]text[/fx]` and the other fixed-catalog text effects. The body is deliberately plain
// text rather than nested HTML; the renderer escapes it and the normal DOMPurify boundary follows.
const textEffect: TokenizerAndRendererExtension = {
  name: "texteffect",
  level: "inline",
  start(src) {
    const i = src.indexOf("[fx:");
    return i < 0 ? undefined : i;
  },
  tokenizer(src) {
    const match = TEXT_EFFECT_RE.exec(src);
    if (!match) return undefined;
    const effect = parseTextEffect(match[0]);
    return effect ? { type: "texteffect", raw: effect.raw, effect: effect.id, text: effect.text } : undefined;
  },
  renderer(token) {
    return textEffectHtml(token.effect, token.text);
  },
};

let configured = false;
function configure() {
  if (configured) return;
  marked.use({ extensions: [textEffect, wikiLink, emoji, mention, spoiler, embed, remoteEmbed, refLink], breaks: true, gfm: true });
  configured = true;
}

// No media/script/raw-HTML tags: emoji + embeds are <span> placeholders the resolver fills.
// h5/h6 stay out (the wikitext converter clamps deep headings to h4); <dl>/<dt>/<dd> and <caption>
// are here for wikitext's definition lists and table captions; `colspan` for the infobox's
// full-width picture and section rows; inert structure, no new capability.
const SANITIZE = {
  ALLOWED_TAGS: [
    "a", "b", "strong", "i", "em", "u", "s", "del", "code", "pre", "span", "br", "p",
    "ul", "ol", "li", "dl", "dt", "dd", "blockquote", "hr", "h1", "h2", "h3", "h4",
    "table", "caption", "thead", "tbody", "tr", "th", "td",
  ],
  ALLOWED_ATTR: [
    "class", "href", "title", "data-wikilink", "data-emoji", "data-embed-cid", "data-alt",
    "data-remote-url",
    "data-mention", "data-spoiler", "data-file-cid", "data-status-id", "data-event-id",
    "data-text-fx", "data-pride", "data-fx-tone", "data-fx-glyph", "data-fx-glyph2", "data-fx-conceal",
    "tabindex", "role", "aria-hidden", "aria-label", "colspan",
  ],
};

/**
 * Render a chat/status message: inline markdown + the custom tokens, sanitized. Pass `me` (the
 * local member's display name) so a mention of yourself gets the extra `mention-me` highlight.
 */
export function renderMessage(text: string, me = ""): string {
  configure();
  selfMentionName = me;
  return DOMPurify.sanitize(marked.parseInline(text ?? "") as string, SANITIZE) as string;
}

// The text-only native route has no workspace media or document resolver yet.
// Keep references readable in their original spelling. Links have no href in
// the WebView. Only a deliberate activation can ask the native shell to open one.
function nativeConceal(text: string, effect?: string, label = "Reveal hidden text"): string {
  const attrs = effect === "censor" || effect === "blur"
    ? `class="text-fx text-fx-${effect}" data-text-fx="${effect}" data-fx-conceal=""`
    : 'class="spoiler" data-spoiler=""';
  return `<span ${attrs} role="button" tabindex="0" title="${label}" aria-label="${label}"><span aria-hidden="true">${escText(text)}</span></span>`;
}

// Summaries also appear inside buttons. Keep them inert, and conceal first so
// truncating inside a long spoiler cannot expose the beginning of its body.
export function nativeMessagePreview(text: string, limit: number): string {
  if (!text.includes("||") && !/\[fx:(blur|censor)\]/i.test(text)) return text.slice(0, limit);
  return nativeSearchText(text).slice(0, limit);
}

// Search what the reader can select, without indexing hidden content or
// turning remote references into network requests.
export function nativeSearchText(text: string): string {
  // Use the same parsed controls as the body. A literal delimiter inside
  // inline code must not consume the opening delimiter of a real spoiler.
  const template = document.createElement("template");
  template.innerHTML = renderNativeMessage(text);
  for (const control of template.content.querySelectorAll("[data-spoiler], [data-fx-conceal]")) {
    control.replaceWith("〔Hidden text〕");
  }
  // textContent omits line break elements, joining unrelated words.
  for (const br of template.content.querySelectorAll("br")) br.replaceWith("\n");
  return template.content.textContent ?? "";
}

// A paste can contain thousands of effects. Keep the whole message readable
// and bound the number of generated elements, including the reveal controls.
function nativePlainBody(text: string): string {
  // Code spans and escaping can change which delimiters pair. Without doing
  // the expensive rich parse, disclose the entire ambiguous region together.
  // Text before the first opener and after the last closer stays visible.
  let first = -1, end = -1;
  for (const marker of text.matchAll(/\|\||\[fx:(?:blur|censor)\]|\[\/fx\]/gi)) {
    if (first < 0) {
      if (marker[0][1] !== "/") first = marker.index;
    } else if (marker[0] === "||" || marker[0][1] === "/") {
      end = marker.index + marker[0].length;
    }
  }
  if (end < 0) return escText(text);
  return escText(text.slice(0, first)) +
    nativeConceal(text.slice(first, end), undefined, "Reveal this section, including all hidden text") +
    escText(text.slice(end));
}

// A file marker exposes only a user-activated lookup in this group's signed
// file index. Remote labels and HTML never choose an origin or a native path.
function nativeFileControl(href: string, label: string): string | undefined {
  const match = /^(?:cid|file):([a-f0-9]{64})$/i.exec(href);
  if (match) return `<a role="link" tabindex="0" data-native-file="${match[1].toLowerCase()}">${escText(label || "File")}</a>`;
}

const nativeText = new Marked({
  gfm: true, breaks: true, extensions: [
    { ...textEffect, renderer(token) {
      return token.effect === "censor" || token.effect === "blur" ? nativeConceal(token.text, token.effect) : textEffectHtml(token.effect, token.text);
    } },
    // These controls have no href. Only the mounted V2 conversation can
    // resolve them against its selected workspace on deliberate activation.
    { ...wikiLink, renderer(token) {
      return `<a role="link" tabindex="0" class="wikilink" data-native-wiki="${escAttr(token.page)}">${escText(token.text)}</a>`;
    } },
    emoji, mention, { ...spoiler, renderer(token) { return nativeConceal(token.text); } },
  ],
  renderer: {
    html(token) { return escText(token.raw); },
    image(token) { return nativeFileControl(token.href, token.text) ?? escText(token.raw); },
    link(token) {
      const file = nativeFileControl(token.href,token.text);
      if (file) return file;
      const local = /^(status|event):([a-zA-Z0-9_-]{1,64})$/.exec(token.href);
      if (local) return `<a role="link" tabindex="0" data-native-${local[1]}="${local[2]}">${escText(token.text)}</a>`;
      const url = token.href.replace(/^https?:\/\//i, scheme => scheme.toLowerCase());
      if (!/^https?:\/\/[^/?#]/.test(url) || /[\s\p{Cc}]/u.test(url) || new TextEncoder().encode(url).length > 4096) return escText(token.raw);
      return `<a role="link" tabindex="0" data-external-url="${escAttr(url)}">${this.parser.parseInline(token.tokens)}</a>`;
    },
  },
});

/** Inline desktop chat formatting for a selected V2 message body. */
export function renderNativeMessage(text: string, me: string | readonly string[] = ""): string {
  selfMentionName = me;
  const value = text ?? "";
  // Four maximum per-character effects still expand to hundreds of DOM nodes.
  const html = value.length > 2048 || value.split(/\[fx:/i, 6).length > 5
    ? nativePlainBody(value) : nativeText.parseInline(value) as string;
  return DOMPurify.sanitize(html, {
    ...SANITIZE, ALLOWED_ATTR: [...SANITIZE.ALLOWED_ATTR, "data-external-url", "data-native-file", "data-native-wiki", "data-native-status", "data-native-event"], ALLOW_DATA_ATTR: false,
  }) as string;
}

/**
 * Render a full wiki page, sanitized. `format` is the page's stored authoring format: `"wiki"` for
 * MediaWiki wikitext, anything else (including omitted) for the markdown default.
 */
export function renderWiki(text: string, format?: string): string {
  configure();
  selfMentionName = ""; // no "mention-me" self-highlight outside chat/status
  const src = text ?? "";
  // The infobox is one block in either format, so it comes out before either converter runs and
  // its values are rendered with THIS page's inline renderer. It leads the output because the
  // card floats at the top right of the article wherever the author wrote the block.
  const { box, rest } = extractInfobox(src);
  const wiki = format === "wiki";
  // __TOC__/__NOTOC__ are directives the page chrome reads (tocDirective), not content, in both.
  const body = wiki ? wikitextToHtml(rest) : (marked.parse(stripMagicWords(rest)) as string);
  const card = box
    ? infoboxHtml(box, wiki ? inlineToHtml : (s) => marked.parseInline(stripMagicWords(s)) as string)
    : "";
  return DOMPurify.sanitize(card + body, SANITIZE) as string;
}

// A shared `.md` in the Files tab is a document someone uploaded, not a page of this server's
// wiki, so it gets its OWN marked instance with none of the app's extensions registered. A
// `[[Page]]` or `![](cid:…)` inside it would otherwise become a placeholder span that nothing in
// the Properties pane ever resolves, i.e. an empty box where the author wrote text. Here that
// syntax stays literal. `breaks` is off too: a plain markdown file follows the standard rule that
// a single newline is not a line break, unlike the chat composer.
const document_ = new Marked({ gfm: true, breaks: false });

/**
 * Render a standalone markdown file (Files tab → Properties → "Rendered"), sanitized with the
 * same strict allow-list as everything else: no media tags, no raw HTML, so an uploaded file
 * cannot pull in a remote URL or inject a live element.
 */
export function renderTextDocument(text: string): string {
  return DOMPurify.sanitize(document_.parse(text ?? "") as string, SANITIZE) as string;
}
