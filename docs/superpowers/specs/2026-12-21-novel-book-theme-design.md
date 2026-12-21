# A "Book" look for the novel reader

Approved by the user 2026-12-21 ("novels first, sounds right"). A small feature.

**Why.** The user wants reading in Inkreel to feel like reading a real book. The novel reader already has Light, Sepia and Dark and a serif font, and it turns pages, but it still looks like a screen: flat colour, no paper, no spine, and pages swap instantly. Novels come first; manga gets a similar treatment later.

**Goals**
- A **Book** choice in the novel reader's Theme row, next to Light, Sepia and Dark.
- **Paper:** warm paper with a faint grain, dark ink-brown text, a serif font, and justified lines with hyphenation.
- **Two facing pages on a wide window:** a soft shadow runs down the middle like a spine, with thin page edges at the outer sides.
- **On each page:** the chapter title sits in the top margin, and page numbers sit in the bottom corners.
- **Page turns slide** the page over like a real one, and can be switched off.
- **Around the book**, a darker plain background, like a book lying on a desk. The reader's bars match it.

**Non-goals.** A paper look or two-page spreads in the manga reader (later, separately); a paper theme for the whole app; a realistic 3D page curl; page textures from photos.

**Anti-goals.** Vertical text and ruby must still render as the publisher set them; the existing theme code already avoids touching them. Turning pages must not feel slower than it does today. Switching theme must not lose the reading position.

## Approaches

- **A. A Book theme inside the novel reader (picked).** It builds on the reader's existing layer for its own look and on its paging library, foliate-js. That library already lays out two columns on a wide window and has a built-in slide animation, so most of the work is styling plus one new setting.
- **B. A paper theme for the whole app.** It touches every screen and still wouldn't give the novel itself a book layout. The user picked novels first.
- **C. A realistic page curl.** A 3D curl in the web view is heavy and fragile with publisher layouts. A slide reads as a page turn without that cost.

## Design

- **Theme:** `Theme::Book` (`book`) in the saved novel settings, a fourth button labelled "Book" in Theme.
  - Older settings without it still load (the enum gains a variant, nothing is renamed).
  - Its colours sit next to the others in the reader's `THEMES`: paper about `#f3e9d2`, ink about `#2f2418`, links a muted brown. The desk around the book is a warm dark, about `#2a2520`.
- **Paper grain:** CSS only (an inline SVG noise as a data URI, which the page's content rules already allow), very faint, on the page background.
- **Text in Book:**
  - Paragraphs are justified with `hyphens: auto`, using the book's language.
  - The font is serif unless the Font row is set to "The book's" and the book sets its own fonts (our call: the Font row keeps working the same way in every theme).
- **Spread:**
  - When the window is wide enough for two columns (foliate's existing rule), Book draws the gap between them as a spine: a soft vertical shadow, darker at the centre. Each outer side gets a thin edge of stacked paper.
  - A narrow window shows one page with an edge on the right.
- **Running head and page numbers:**
  - The chapter title sits small, centred, in the top margin of each page.
  - Page numbers are small, in the outer bottom corner of each page.
  - The numbers are the book's own printed page numbers when it has a page list. Otherwise they count screen pages within the chapter, for example "3 / 18" (our call: EPUBs usually have no page numbers, and a chapter count stays stable when the window is resized).
- **Page turn:** a new setting `page_turn` with the values Slide and Instant, shown as a "Page turn" row in Text and layout.
  - Slide uses foliate's built-in `animated` slide, which Instant turns off.
  - It applies to every theme in Pages layout. The default is Slide (our call: the user asked for turns that feel like a book; it's one click to go back to Instant).
- **Desk:** in Book, the reader's top and bottom bars and the area around the pages use the desk colour, with paper-coloured controls.
- **Scroll layout:** paper colours and grain still apply in Book, but there's no spine, no edges and no page numbers, because there are no pages.

## Left to the builder

- The exact colours and shadow strengths, judged on screenshots in the virtual display. The page and spine must look like a book, not a gradient demo.
- Where the running head and page numbers are drawn (inside the paginator's margins or as an overlay over the stage), as long as they line up with each page.
- Tests:
  - The saved settings accept `book` and `page_turn` (core unit tests).
  - The reader is checked by autopilot (`novel set:theme=book`, `novel-shot`) in the virtual display: one page, two facing pages, Scroll layout, and Page turn set to Instant.
