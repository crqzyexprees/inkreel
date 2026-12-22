// Inkreel's novel reader page: foliate-js plus a small toolbar, contents and settings.
// Book text is untrusted: it is only ever put on screen with textContent, never as HTML, and
// the page only talks to the helper through the few messages it checks (see main.rs PageMsg).
import './foliate-js/view.js'

const $ = s => document.querySelector(s)
const post = msg => {
    try { window.ipc.postMessage(JSON.stringify(msg)) } catch (e) { console.error(e) }
}

const THEMES = {
    light: { bg: '#ffffff', fg: '#1b1b1b', link: '#1c5fb8', ui: '#f2f1ef', uiFg: '#4a4a4a', line: 'rgba(0,0,0,.12)' },
    sepia: { bg: '#f5ecd9', fg: '#43341f', link: '#8a4b12', ui: '#eadfc6', uiFg: '#5b4a31', line: 'rgba(67,52,31,.16)' },
    dark: { bg: '#17171b', fg: '#d9d5cc', link: '#8fb8f2', ui: '#202026', uiFg: '#c4c0b8', line: 'rgba(255,255,255,.12)' },
    // Paper on a dark desk; the bars and panels are the desk.
    book: { bg: '#f3e9d2', fg: '#2f2418', link: '#7a4a24', ui: '#2a2520', uiFg: '#e6d8bb', line: 'rgba(243,233,210,.14)', desk: '#2a2520' },
}
// Book's paper grain: faint brown noise, as an inline SVG (the page's CSP allows data: images).
const GRAIN = `url("data:image/svg+xml,${encodeURIComponent(
    "<svg xmlns='http://www.w3.org/2000/svg' width='180' height='180'>"
    + "<filter id='n'><feTurbulence type='fractalNoise' baseFrequency='.85' numOctaves='3' stitchTiles='stitch'/>"
    + "<feColorMatrix values='0 0 0 0 .32  0 0 0 0 .24  0 0 0 0 .13  0 0 0 .16 0'/></filter>"
    + "<rect width='100%' height='100%' filter='url(#n)'/></svg>")}")`
const MARGINS = {
    narrow: { gap: '3%', margin: '28px', inline: '960px' },
    normal: { gap: '6%', margin: '48px', inline: '720px' },
    wide: { gap: '11%', margin: '72px', inline: '600px' },
}
const FONT_STEPS = [60, 70, 80, 90, 100, 110, 120, 135, 150, 175, 200, 250]

// Elements whose text colour a theme may override. Never touches writing-mode, text-orientation
// or ruby layout, so vertical text and ruby render as the publisher set them.
const TEXT = 'p, div, span, li, dd, dt, dl, blockquote, h1, h2, h3, h4, h5, h6, td, th, caption, figcaption, '
    + 'em, i, b, strong, small, big, cite, q, sup, sub, ruby, rb, rt, rp, rtc, section, article, aside, header, '
    + 'footer, nav, pre, code, font, center, label, abbr, s, u, mark, time, var, kbd, samp, hgroup, address'

// Publisher styling by default: the "before" sheet loses to the book's own CSS, "after" wins.
const bookCSS = s => {
    const t = THEMES[s.theme] ?? THEMES.light
    const book = s.theme === 'book'
    const before = `
        html { color-scheme: ${s.theme === 'dark' ? 'dark' : 'light'}; background: ${t.bg}; color: ${t.fg};${book ? ' font-family: serif;' : ''} }
        a:any-link { color: ${t.link}; }`
    let after = `
        pre { white-space: pre-wrap !important; }`
    // Scales the book's own root size (measured on load, see markBase), so 150% means 1.5×.
    if (s.font_size !== 100) after += `
        html[data-ink-base] { font-size: calc(var(--ink-base) * ${s.font_size / 100}) !important; }`
    if (s.theme !== 'light') after += `
        html, body { background: ${t.bg}${book ? ` ${GRAIN}` : ''} !important; color: ${t.fg} !important; }
        :is(${TEXT}) { color: inherit !important; background-color: transparent !important; }
        a:any-link, a:any-link :is(${TEXT}) { color: ${t.link} !important; }`
    // Justified like print, except vertical text and paragraphs the publisher centred or aligned to
    // the end (scene breaks, signatures; marked on load by markDoc).
    if (book) after += `
        html[data-ink-justify]:not([data-ink-vertical]) p:not([data-ink-keep-align]) { text-align: justify !important; hyphens: auto !important; -webkit-hyphens: auto !important; }`
    if (!s.publisher_font) after += `
        body, body :not(code, pre, kbd, samp, tt, code *, pre *) { font-family: serif !important; }`
    return [before, after]
}

let view = null
let settings = null
let dev = false
let pending = null
let timer = 0
let tocButtons = []
let lastWheel = 0
let lastDetail = null
let layoutFrame = 0

const showMessage = text => {
    const m = $('#message')
    m.textContent = text
    m.hidden = !text
}

const formatTitle = x => {
    if (!x) return ''
    if (typeof x === 'string') return x
    return x[Object.keys(x)[0]] ?? ''
}

// Remember the publisher's root text size before our size rule (which needs this mark) applies.
function markBase(doc) {
    const html = doc.documentElement
    if (html.hasAttribute('data-ink-base')) return
    html.style.setProperty('--ink-base', doc.defaultView.getComputedStyle(html).fontSize)
    html.setAttribute('data-ink-base', '')
}

// Mark vertical documents (Book leaves their alignment alone). Hyphenation's language needs nothing
// here: foliate gives documents with no language the book's on load.
function markDoc(doc) {
    const html = doc.documentElement
    if (doc.body && doc.defaultView.getComputedStyle(doc.body).writingMode.startsWith('vertical'))
        html.setAttribute('data-ink-vertical', '')
    // Before Book's justify rule can apply (it needs data-ink-justify), keep the paragraphs the
    // publisher centred or aligned to the end as they are.
    if (!html.hasAttribute('data-ink-justify')) {
        const keep = new Set(['center', 'right', 'end', '-webkit-center', '-webkit-right'])
        for (const p of doc.querySelectorAll('p')) {
            const style = doc.defaultView.getComputedStyle(p)
            if (keep.has(style.textAlign) || (style.direction === 'rtl' && style.textAlign === 'left'))
                p.setAttribute('data-ink-keep-align', '')
        }
        html.setAttribute('data-ink-justify', '')
    }
}

const paged = () => settings?.flow !== 'scrolled'

function applyChrome() {
    const t = THEMES[settings.theme] ?? THEMES.light
    const root = document.documentElement
    root.dataset.theme = settings.theme
    for (const [k, v] of Object.entries({ bg: t.bg, fg: t.fg, ui: t.ui, 'ui-fg': t.uiFg, line: t.line, desk: t.desk ?? t.ui }))
        root.style.setProperty(`--${k}`, v)
    $('#font-size').textContent = `${settings.font_size}%`
    for (const seg of document.querySelectorAll('.seg[data-key]')) {
        const value = String(settings[seg.dataset.key])
        for (const b of seg.querySelectorAll('button')) b.classList.toggle('on', b.dataset.value === value)
    }
}

function applySettings() {
    applyChrome()
    if (!view?.renderer) return
    const r = view.renderer
    const m = MARGINS[settings.margins] ?? MARGINS.normal
    r.setAttribute('flow', paged() ? 'paginated' : 'scrolled')
    r.setAttribute('gap', m.gap)
    r.setAttribute('margin', m.margin)
    r.setAttribute('max-inline-size', m.inline)
    r.setStyles?.(bookCSS(settings))
    setAnimated()
    layoutBook()
}

const bookPages = () => settings?.theme === 'book' && paged()

// Pages layout: one or two pages per screen (the Per screen setting). Auto is foliate's own rule:
// two when the reading area is landscape and wider than one column. Foliate decides by the area's
// shape, so two pages on a square or tall window need a landscape area: it gets a little shorter.
// Book also lies on the desk: 24 px of desk around the paper, 48 px of page margin beside each column.
function layoutBook() {
    const book = $('#book')
    const r = view?.renderer
    if (!book || !r) return
    const stage = $('#stage')
    const paper = bookPages()
    book.classList.toggle('pages', paper)
    for (const k of ['width', 'height', 'top', 'bottom']) book.style[k] = ''
    if (paged()) {
        const inline = parseFloat((MARGINS[settings.margins] ?? MARGINS.normal).inline)
        const desk = paper ? 24 : 0
        const maxWidth = stage.clientWidth - 2 * desk
        const maxHeight = stage.clientHeight - 2 * desk
        const pagesWide = k => paper ? Math.min(maxWidth, k * (inline + 96)) : maxWidth
        const columns = settings.spread === 'one' ? 1 : settings.spread === 'two' ? 2
            : pagesWide(2) > maxHeight && stage.clientWidth > inline ? 2 : 1
        r.setAttribute('max-column-count', columns)
        const width = Math.max(0, pagesWide(columns))
        const height = columns === 2 ? Math.min(maxHeight, width - 1) : maxHeight
        if (paper) book.style.width = `${width}px`
        if (height < maxHeight) Object.assign(book.style, {
            height: `${Math.max(0, height)}px`, top: `${(stage.clientHeight - height) / 2}px`, bottom: 'auto',
        })
    } else r.setAttribute('max-column-count', 2)
    markPages()
}

// The running head (chapter title) and page numbers in each page's margins, and the spine when
// foliate laid out two facing pages. Numbers are the book's printed ones when it has a page list,
// else (and on pages with no printed number, like front matter) pages within the chapter. Vertical text gets no spine: foliate's two marginals there follow
// the window's width, not facing pages, so it counts one page per screen.
function markPages() {
    const r = view?.renderer
    const book = $('#book')
    if (!r || !book) return
    const heads = r.heads ?? []
    const feet = r.feet ?? []
    const on = bookPages()
    const doc = r.getContents?.()?.[0]?.doc
    const vertical = !!doc?.documentElement.hasAttribute('data-ink-vertical')
    book.classList.toggle('spread', on && !vertical && heads.length === 2)
    const label = on ? (lastDetail?.tocItem?.label ?? '').trim() : ''
    // Vertical text has one page per screen: one head and one foot, across the whole margin.
    const oneCell = (el, i) => {
        const cell = el.parentElement
        if (!cell) return
        cell.style.gridColumn = on && vertical && i === 0 ? '1 / -1' : ''
        cell.style.display = on && vertical && i > 0 ? 'none' : ''
    }
    heads.forEach((h, i) => {
        h.textContent = vertical && i > 0 ? '' : label
        h.style.fontFamily = on ? 'serif' : ''
        h.style.fontStyle = on ? 'italic' : ''
        oneCell(h, i)
    })
    const n = vertical ? 1 : feet.length
    const printed = on ? printedLabel(r) : null
    const counted = on && r.pages > 2
    const total = counted ? textPages(r, doc, n) : 0
    feet.forEach((f, i) => {
        let text = ''
        const page = (r.page - 1) * n + i + 1
        if (printed != null) text = i === 0 ? String(printed) : ''
        else if (counted && i < n && page <= total) text = `${page} / ${total}`
        f.textContent = text
        f.style.fontFamily = on ? 'serif' : ''
        f.style.textAlign = on ? (n > 1 && i === 0 ? 'start' : 'end') : ''
        oneCell(f, i)
    })
}

// Pages of the current section that hold text. Foliate counts whole screens, so on two facing pages
// a chapter's last screen can end on a blank page; this measures the text as foliate does (the far
// edge of the body's contents), in pages, and only ever drops blank pages from the last screen.
function textPages(r, doc, n) {
    const screens = r.pages - 2
    if (n < 2 || !doc?.body) return screens * n
    const range = doc.createRange()
    range.selectNodeContents(doc.body)
    const root = doc.documentElement.getBoundingClientRect()
    const text = range.getBoundingClientRect()
    const end = r.getAttribute('dir') === 'rtl' ? root.right - text.left : text.right - root.left
    const pages = Math.ceil((end - 1) / (r.size / n))
    return Math.min(screens * n, Math.max((screens - 1) * n + 1, pages))
}

// The book's printed page number where the screen starts (foliate's own pageItem is the page at the
// screen's end, a page too late on two facing pages). Null when the book has no page list.
function printedLabel(r) {
    const d = lastDetail
    if (!d?.pageItem) return null
    const index = r.getContents?.()?.[0]?.index
    let item = null
    if (d.range && index != null) {
        const start = d.range.cloneRange()
        start.collapse(true)
        // Before the section's first page break: that break's page.
        item = view.getProgressOf(index, start)?.pageItem ?? view.getProgressOf(index)?.pageItem
    }
    return (item ?? d.pageItem).label ?? null
}

function changeSettings(change) {
    settings = { ...settings, ...change }
    applySettings()
    post({ type: 'settings', settings })
}

function flush() {
    clearTimeout(timer)
    if (pending) post(pending)
    pending = null
}

function onRelocate({ detail }) {
    lastDetail = detail
    markPages()
    const { fraction, tocItem, cfi } = detail
    $('#percent').textContent = `${Math.round(fraction * 100)}%`
    $('#progress').value = fraction
    $('#chapter').textContent = tocItem?.label ? ` · ${tocItem.label.trim()}` : ''
    for (const b of tocButtons) b.classList.toggle('current', !!tocItem && b.dataset.href === tocItem.href)
    if (typeof cfi !== 'string') return
    pending = { type: 'position', cfi, fraction, at_end: fraction >= 0.999, chapter: tocItem?.label?.trim() ?? null }
    clearTimeout(timer)
    timer = setTimeout(flush, 400)
}

// Page turns slide (foliate's own animation) unless Instant is chosen; Pages layout only.
const setAnimated = () => view?.renderer?.toggleAttribute('animated', paged() && settings.page_turn !== 'instant')

// Instant turns lock foliate for about 100 ms, so it takes at most one press per this many ms.
const INSTANT_PACE = 110
let turning = false
let turnQueue = []
let lastAsked = 0

// Every page turn goes through here (`dir` is a foliate View method: next, prev, goLeft, goRight).
// Foliate ignores turns while a slide runs (300 ms). Presses made meanwhile are kept, at most one
// per INSTANT_PACE (as many as Instant would have taken), and done right after it without a slide:
// quick presses and a held key turn as many pages as with Instant, and stop soon after the key does.
async function turn(dir) {
    if (!view) return
    const now = performance.now()
    if (turning) {
        if (now - lastAsked >= INSTANT_PACE) {
            turnQueue.push(dir)
            lastAsked = now
        }
        return
    }
    lastAsked = now
    if (!view.renderer?.hasAttribute('animated')) return view[dir]()
    turning = true
    try {
        await view[dir]()
        while (turnQueue.length && view) {
            const next = turnQueue.shift()
            view.renderer?.removeAttribute('animated')
            try {
                await view[next]()
            } finally {
                setAnimated()
            }
        }
    } finally {
        turning = false
        turnQueue = []
    }
}

// Returns true if the key was used.
function key(k, shift = false) {
    if (k === 'Escape') {
        if (!closePanels()) close()
        return true
    }
    if (!view) return false
    if (k === 'ArrowLeft') turn('goLeft')
    else if (k === 'ArrowRight') turn('goRight')
    else if (k === 'PageDown' || (k === ' ' && !shift)) turn('next')
    else if (k === 'PageUp' || (k === ' ' && shift)) turn('prev')
    else if (paged() && k === 'ArrowDown') turn('next')
    else if (paged() && k === 'ArrowUp') turn('prev')
    else return false
    return true
}

function onKeydown(e) {
    if (e.ctrlKey || e.altKey || e.metaKey) return
    if (e.target?.id === 'progress' && e.key.startsWith('Arrow')) return
    if (key(e.key, e.shiftKey)) e.preventDefault()
}

function onWheel(e) {
    if (!paged() || !view || Math.abs(e.deltaY) < Math.abs(e.deltaX)) return
    e.preventDefault()
    const now = Date.now()
    if (now - lastWheel < 250) return
    lastWheel = now
    if (e.deltaY > 0) turn('next')
    else if (e.deltaY < 0) turn('prev')
}

function buildTOC(items) {
    const make = list => {
        const ol = document.createElement('ol')
        for (const item of list) {
            const li = document.createElement('li')
            const b = document.createElement('button')
            b.textContent = (item.label ?? '').trim() || '—'
            if (item.href) {
                b.dataset.href = item.href
                b.addEventListener('click', () => {
                    view.goTo(item.href).catch(e => console.error(e))
                    closePanels()
                })
            }
            li.append(b)
            if (item.subitems?.length) li.append(make(item.subitems))
            ol.append(li)
        }
        return ol
    }
    const nav = $('#toc-list')
    nav.replaceChildren(items.length ? make(items) : Object.assign(document.createElement('p'), { textContent: 'This book has no table of contents.' }))
    tocButtons = [...nav.querySelectorAll('button[data-href]')]
}

function openPanel(id) {
    const was = !$(id).hidden
    closePanels()
    if (was) return
    $(id).hidden = false
    $('#scrim').hidden = false
    if (id === '#toc') (document.querySelector('#toc button.current') ?? tocButtons[0])?.scrollIntoView({ block: 'center' })
}

function closePanels() {
    const open = !$('#toc').hidden || !$('#settings').hidden
    $('#toc').hidden = true
    $('#settings').hidden = true
    $('#scrim').hidden = true
    return open
}

function close() {
    flush()
    post({ type: 'close' })
}

async function open({ title, cfi, settings: s, dev: d }) {
    settings = s
    dev = !!d
    applyChrome()
    $('#book-title').textContent = title
    document.title = title
    try {
        const res = await fetch('book')
        if (!res.ok) throw new Error(`the file couldn't be read (${res.status})`)
        const file = new File([await res.blob()], 'book.epub', { type: 'application/epub+zip' })
        view = document.createElement('foliate-view')
        await view.open(file)
    } catch (e) {
        view = null
        const message = `This EPUB couldn't be opened: ${e?.message ?? e}`
        showMessage(message)
        post({ type: 'error', message })
        return
    }
    showMessage('')
    const frame = document.createElement('div')
    frame.id = 'book'
    frame.append(view)
    $('#stage').append(frame)
    const { book } = view
    // A resource that fails to load shouldn't stop the section from showing.
    book.transformTarget?.addEventListener('data', ({ detail }) => {
        detail.data = Promise.resolve(detail.data).catch(e => {
            console.error(e)
            return ''
        })
    })
    view.addEventListener('relocate', onRelocate)
    view.addEventListener('load', ({ detail: { doc } }) => {
        markBase(doc)
        markDoc(doc)
        doc.addEventListener('keydown', onKeydown)
        doc.addEventListener('wheel', onWheel, { passive: false })
    })
    view.addEventListener('external-link', e => {
        e.preventDefault()
        const url = e.detail.href_ ?? e.detail.a?.getAttribute('href')
        if (typeof url === 'string') post({ type: 'link', url })
    })
    applySettings()
    const name = formatTitle(book.metadata?.title).trim() || title
    $('#book-title').textContent = name
    document.title = name
    $('#progress').dir = book.dir === 'rtl' ? 'rtl' : 'ltr'
    buildTOC(book.toc ?? [])
    await view.init({ lastLocation: cfi ?? undefined, showTextStart: true })
    post({ type: 'opened', title: name })
}

// Developer autopilot only (the helper drops these unless it runs with INKREEL_NOVEL_DEV=1).
async function devAction(action) {
    const [cmd, arg = ''] = action.split(/:(.*)/s)
    if (cmd === 'toc') openPanel('#toc')
    else if (cmd === 'toc-go') tocButtons[Number(arg)]?.click()
    else if (cmd === 'settings') openPanel('#settings')
    else if (cmd === 'panels-close') closePanels()
    else if (cmd === 'set') {
        const [k, v] = arg.split('=')
        changeSettings({ [k]: k === 'font_size' ? Number(v) : k === 'publisher_font' ? v === 'true' : v })
    }
    else if (cmd === 'key') key(arg === 'Space' ? ' ' : arg)
    else if (cmd === 'keys') for (const k of arg.split(',')) {
        key(k === 'Space' ? ' ' : k)
        await new Promise(r => setTimeout(r, 60))
    }
    else if (cmd === 'size') {
        const [width, height] = arg.split('x').map(Number)
        post({ type: 'dev_resize', width, height })
    }
    await new Promise(r => setTimeout(r, cmd === 'size' ? 1500 : 600))
    const r = view?.renderer
    const doc = view?.renderer?.getContents?.()?.[0]?.doc
    const body = doc?.body && doc.defaultView.getComputedStyle(doc.body)
    const p = doc?.querySelector('p')
    const para = p && doc.defaultView.getComputedStyle(p)
    // Which of the screen's pages have text on them, from each text line's own box (LTR only).
    const pageHasText = () => {
        if (!r?.feet?.length || !doc?.body || r.scrolled) return null
        const n = r.feet.length
        const pitch = r.size / n
        const left = doc.documentElement.getBoundingClientRect().left
        const rects = []
        const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT)
        for (let t = walker.nextNode(); t; t = walker.nextNode()) {
            if (!t.data.trim()) continue
            const range = doc.createRange()
            range.selectNodeContents(t)
            rects.push(...[...range.getClientRects()].filter(x => x.width > 0))
        }
        return Array.from({ length: n }, (_, i) => {
            const a = ((r.page - 1) * n + i) * pitch
            return rects.some(x => x.right - left > a + 1 && x.left - left < a + pitch - 1)
        })
    }
    return JSON.stringify({
        animated: r?.hasAttribute('animated') ?? false,
        columns: r?.heads?.length ?? 0,
        heads: r?.heads?.map(h => h.textContent.slice(0, 40)),
        feet: r?.feet?.map(f => f.textContent),
        spread: $('#book')?.classList.contains('spread') ?? false,
        bookWidth: $('#book')?.clientWidth,
        bookHeight: $('#book')?.clientHeight,
        stageWidth: $('#stage').clientWidth,
        pages: r && !r.scrolled ? `${r.page}/${r.pages}` : null,
        pageHasText: pageHasText(),
        bodyAlign: para?.textAlign,
        sceneAlign: doc && doc.querySelector('p.scene') && doc.defaultView.getComputedStyle(doc.querySelector('p.scene')).textAlign,
        attribAlign: doc && doc.querySelector('p.attrib') && doc.defaultView.getComputedStyle(doc.querySelector('p.attrib')).textAlign,
        hyphens: para && (para.hyphens || para.webkitHyphens),
        htmlBackground: doc && doc.defaultView.getComputedStyle(doc.documentElement).backgroundImage.slice(0, 40),
        cfi: view?.lastLocation?.cfi,
        fraction: view?.lastLocation?.fraction,
        chapter: view?.lastLocation?.tocItem?.label,
        toc: tocButtons.length,
        writingMode: body?.writingMode,
        fontFamily: body?.fontFamily,
        fontSize: doc && doc.defaultView.getComputedStyle(doc.documentElement).fontSize,
        color: body?.color,
        settings,
    })
}

window.inkreel = {
    open: args => open(args).catch(e => post({ type: 'error', message: String(e?.message ?? e) })),
    key: k => key(k),
    close,
    dev: action => {
        if (!dev) return
        devAction(action).then(info => post({ type: 'dev_done', info }), e => post({ type: 'dev_done', info: `error: ${e}` }))
    },
}

document.addEventListener('keydown', onKeydown)
document.addEventListener('wheel', onWheel, { passive: false })
window.addEventListener('resize', () => {
    cancelAnimationFrame(layoutFrame)
    layoutFrame = requestAnimationFrame(layoutBook)
})
$('#toc-button').addEventListener('click', () => openPanel('#toc'))
$('#settings-button').addEventListener('click', () => openPanel('#settings'))
$('#close-button').addEventListener('click', close)
$('#scrim').addEventListener('click', closePanels)
$('#left').addEventListener('click', () => turn('goLeft'))
$('#right').addEventListener('click', () => turn('goRight'))
$('#progress').addEventListener('change', e => view?.goToFraction(parseFloat(e.target.value)))
$('#font-down').addEventListener('click', () => {
    const smaller = FONT_STEPS.filter(x => x < settings.font_size)
    if (smaller.length) changeSettings({ font_size: smaller.at(-1) })
})
$('#font-up').addEventListener('click', () => {
    const bigger = FONT_STEPS.find(x => x > settings.font_size)
    if (bigger) changeSettings({ font_size: bigger })
})
for (const seg of document.querySelectorAll('.seg[data-key]')) {
    for (const b of seg.querySelectorAll('button')) b.addEventListener('click', () => {
        const key = seg.dataset.key
        const v = b.dataset.value
        changeSettings({ [key]: key === 'publisher_font' ? v === 'true' : v })
    })
}
// Buttons shouldn't keep focus, so Space keeps turning pages.
document.addEventListener('mouseup', () => requestAnimationFrame(() => document.activeElement?.blur?.()))
window.addEventListener('beforeunload', flush)

post({ type: 'ready' })
