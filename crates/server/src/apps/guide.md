# Making a page for the person

A page is one HTML file in your folder, its CSS and JavaScript inside it. Show it with `show_page`; the person opens
it from the card and can keep it among their apps. Libraries load only from cdn.jsdelivr.net, unpkg.com and
cdnjs.cloudflare.com; images only as data: or blob: addresses; nothing else is reachable.

Work in this order:

1. Keep the page's data in your tables (`table_define`, `row_add`), not inside the page, so you and the page work on
   the same rows. A choice column holds a stage or a status; a number column an amount; a date column a date.
2. Write the page with `openrustbot.ui` (below). Set `<html lang="tr">` (or the person's language) and
   `<meta name="viewport" content="width=device-width, initial-scale=1">`.
3. When you have `page_preview`, look at it with it (and `window: "phone"` when the person uses the phone). Fix every error it reports
   and anything that looks wrong in the picture, and look again. Give it `press: ["Ekle"]` to see the form or window a
   button opens. The person sees nothing of a look, and their app keeps the page it had until you show it.
4. Show it with `show_page`. To change it, write the file again and show it again; it stays the same app with its data.

## Data the page reaches

- `await openrustbot.table("Customers")` gives `{name, columns: [{name, kind, options}], rows: [{id, values}]}`,
  rows newest first, values by column name.
- `openrustbot.rows(t)`, `addRow(t, {Column: value})` (gives the id), `updateRow(t, id, {Column: value})` (null
  empties a cell), `deleteRow(t, id)`, `tables()`. A refused write throws an Error with the reason: show it.
- `localStorage` works and is kept on the server for the person; read it with `app_data`.
- `await openrustbot.tell("Approve offer 42")` writes to you in the person's chat with you, as the page's words. It
  works only while the person presses something (call it in a click handler), a few times a minute. Use it for a
  choice you act on: approve, call, send a reminder. It never answers a card or approves a step that waits.
- The page cannot make or delete a table, reach the person's account, or send anything elsewhere.
- The server adds an ask button at the page's bottom right corner (44 px, 16 px from the edges): the person asks you
  about the page there, or points at a part of it and asks for a change, and you get it in your chat with the file
  and the part. Keep fixed controls of your own away from that corner. Show the page again after a change; the open
  page reloads itself.

## The kit: `const ui = openrustbot.ui`

Every call gives an element. Text is always shown as text. Numbers are written in the page's language.

Frame:
- `ui.page({title, subtitle, actions: [buttons]}, ...parts)`: append it to `document.body`.
- `ui.grid(...cards)`: cards side by side, one column on a phone.
- `ui.card({title, badge, warn, note, source, wide, actions}, ...parts)`: `wide` spans the row (tables, boards,
  long charts).
- `ui.tabs([{label, content: () => element}])`, `ui.dialog({title}, ...parts)` gives `{node, close}`.
- `ui.button(label, onClick, {kind: "primary" | "danger" | "plain", tell: "text"})`: with `tell`, pressing it sends
  that text to you. An onClick that returns a promise keeps the button busy until it is done, and a failure is shown.
- `ui.toast(text, {error})`, `ui.empty(text)`, `ui.list([text])`.

Figures:
- `ui.stat({label, value, unit, sub, change, changeLabel, good: "up" | "down", trend: [numbers]})`, several with
  `ui.stats([...])`. `change` is a percent (12.5 means +12,5 %), shown with an arrow, green when it is good news.
- `ui.meter({label, value, max, unit, note})` for progress against a goal.
- `ui.rows([{label, value, unit, note}], {unit, total: {label, value}})` for label and amount lines.
- `ui.number(v, {unit, decimals})`, `ui.compact(v, {unit})` (2,13 Mn), `ui.date("2026-12-12")`.

Tables and work on rows:
- `ui.table({columns: [{label, key, unit, kind, badge, format: (value, row) => text or element}], rows, total,
  search, sort: {by, desc}, pageSize, onRow: (row) => …})`: search shows from 10 rows, headers sort, 50 rows a page.
  It gives `.update(rows)`.
- `ui.records({table, title, columns, form, required, long, labels, units, defaults, filter, sort, add, edit,
  remove, every, onChange})`: one of your tables, whole: listed, searched, a row opened to change or delete it, new
  rows from a form made of its columns. `columns` picks the columns listed, `form` those in the form, `required` and
  `long` (a text area) name columns, `defaults` fills a new row. It reads again every `every` seconds (60; 0 never)
  and after each change, and calls `onChange(rows, columns)` after each read, to redraw figures beside it.
- `ui.board({table, stage, stages, item, fields, sum, units, title, filter, every, onChange, ...as records})`: rows
  as cards in a lane for each choice of the `stage` column, moved with their arrows or dragged; `item` is the column
  a card is titled with, `fields` the ones under it, `sum` the number column added up in each lane's head.
- `ui.form({columns, values, required, long, labels, submit, onSubmit: async (values) => …, onCancel})`.

Charts (keep to one measure per chart; never two axes):
- `ui.bars({data: [[label, value]], unit, horizontal, labels: "all" | "none", height})`: columns for days or months,
  horizontal for named things.
- `ui.line({labels, series: [{name, values}], unit, area, height})` or `{data: [[label, value]]}` for one line:
  change over time.
- `ui.stack({labels, series: [{name, values}], unit})`: columns made of their parts.
- `ui.funnel({data: [[step, count]], unit})`: steps with the share kept from the one before.
- `ui.donut({data: [[label, value]], unit, total, totalLabel})`: shares of one whole (where money or time went),
  as a ring with the total in its middle; up to 8 slices, the smallest put together past that.
- `ui.spark(values)`: a small line beside a figure.
- `ui.live(() => element or promise, {every})`: a part drawn again from fresh data every `every` seconds (30), with
  the time it was read.

## A small CRM, as an example

```html
<!doctype html><html lang="tr"><head><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Müşteriler</title></head><body><script>
const ui = openrustbot.ui;
const figures = document.createElement('div');
// Called by the board after each read, so the figures follow what moved.
const draw = (rows) => {
  const open = rows.filter((r) => r.values.Aşama !== 'Kazanıldı' && r.values.Aşama !== 'Kaybedildi');
  figures.replaceChildren(ui.stats([
    { label: 'Açık fırsat', value: open.length },
    { label: 'Açık tutar', value: open.reduce((s, r) => s + (r.values.Tutar || 0), 0), unit: '₺', compact: true },
  ]));
};
document.body.append(ui.page({ title: 'Müşteriler', subtitle: 'Satış takibi' },
  ui.grid(ui.card({ title: 'Özet' }, figures)),
  ui.board({ table: 'Fırsatlar', stage: 'Aşama', item: 'Firma', fields: ['Tutar', 'Kapanış'], sum: 'Tutar',
    units: { Tutar: '₺' }, required: ['Firma'], onChange: draw }),
  ui.card({ title: 'Bugün' }, ui.button('Bugün aranacakları hazırla', null,
    { tell: 'Bugün aranacak müşterilerin listesini hazırla.' })),
  ui.records({ table: 'Müşteriler', columns: ['Firma', 'Kişi', 'Telefon', 'Şehir'], long: ['Not'],
    required: ['Firma'] }),
));
</script></body></html>
```

## Looks

- Put each fact once: the date the data is from in the subtitle or one badge, not on every card.
- One colour for one series; several series get the kit's colours and a legend. Don't colour text by series.
- If you draw a chart yourself, keep it under about 240px tall, its text the page's size and not scaled with it, its
  numbers short, and a tooltip on each mark.
