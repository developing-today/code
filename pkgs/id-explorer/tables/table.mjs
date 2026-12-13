// Local-only UTF-8 delimited text. The source and JSON export keep values as
// strings, including leading zeroes and whitespace. No type guessing.
export const maxBytes = 2 * 1024 * 1024;
const maxRows = 20_000;
const maxColumns = 64;
const maxCells = 100_000;
const separators = [",", "\t", ";"];

function detect(text) {
  const counts = new Map(separators.map(c => [c, 0]));
  let quoted = false;
  for (const c of text) {
    if (c === '"') quoted = !quoted; // Doubled quotes leave the state unchanged.
    else if (!quoted && (c === "\r" || c === "\n")) break;
    else if (!quoted && counts.has(c)) counts.set(c, counts.get(c) + 1);
  }
  return separators.find(c => counts.get(c) === Math.max(...counts.values()));
}

export function parse(text, { separator = "auto", headings = true } = {}) {
  if (text.length > maxBytes || new TextEncoder().encode(text).length > maxBytes)
    throw new Error("Choose up to 2 MiB of text.");
  if (/[\x00-\x08\x0B\x0C\x0E-\x1F]/.test(text))
    throw new Error("Use UTF-8 text. Export a spreadsheet as CSV first.");
  text = text.replace(/^\uFEFF/, "").replace(/^[\r\n]+/, "");
  if (separator === "auto") separator = detect(text);
  if (!separators.includes(separator)) throw new Error("Choose a supported separator.");

  const rows = [];
  let headers, row = [], field = "", quoted = false, closed = false;
  const position = () => "Entry " + (rows.length + (headers && headings ? 2 : 1));
  function endField() {
    if (row.length >= maxColumns) throw new Error("Choose up to 64 columns.");
    row.push(field);
    field = "";
    closed = false;
  }
  function endRow() {
    if (!row.length && !field && !closed) return; // Skip empty physical lines only.
    endField();
    if (!headers && headings) {
      headers = row;
      if (headers.some(h => !h.trim() || h.length > 80) || new Set(headers).size !== headers.length)
        throw new Error("Use distinct column names of 1–80 characters or turn off the first-row option.");
    } else {
      headers ??= row.map((_, i) => "Column " + (i + 1));
      if (row.length !== headers.length)
        throw new Error(position() + " has " + row.length + " fields. Expected " + headers.length + ". Check the separator.");
      if (rows.length >= maxRows || (rows.length + 1) * headers.length > maxCells)
        throw new Error("Choose up to 20,000 rows and 100,000 data cells.");
      rows.push(row);
    }
    row = [];
  }

  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c !== '"') field += c;
      else if (text[i + 1] === '"') { field += '"'; i++; }
      else { quoted = false; closed = true; }
    } else if (c === separator) {
      endField();
    } else if (c === "\r" || c === "\n") {
      endRow();
      if (c === "\r" && text[i + 1] === "\n") i++;
    } else if (closed) {
      throw new Error(position() + " has extra text after a closing quote.");
    } else if (c === '"') {
      if (field) throw new Error(position() + " has an unexpected quote. Use two quotes inside a quoted field.");
      quoted = true;
    } else field += c;
    if (field.length > 32_768) throw new Error(position() + " contains a cell longer than 32,768 characters.");
  }
  if (quoted) throw new Error(position() + " has an unclosed quote.");
  endRow();
  if (!rows.length) throw new Error("Include at least one data row or turn off the first-row option.");
  return { headers, rows, separator };
}

export function select(table, columns, query, unique) {
  const headers = columns.map(i => table.headers[i]);
  const needle = query.toLowerCase();
  const seen = new Set();
  const rows = [];
  let duplicates = 0;
  if (columns.length) for (const source of table.rows) {
    const row = columns.map(i => source[i]);
    if (needle && !row.some(value => value.toLowerCase().includes(needle))) continue;
    if (unique) {
      const key = JSON.stringify(row);
      if (seen.has(key)) { duplicates++; continue; }
      seen.add(key);
    }
    rows.push(row);
  }
  return { headers, rows, duplicates };
}

export function json({headers, rows}) {
  return JSON.stringify(rows.map(row => Object.fromEntries(headers.map((h, i) => [h, row[i]]))));
}

// Spreadsheet readers may execute quoted fields. Mark risky values as text,
// even when an invisible prefix obscures the first character.
function protectedText(value) {
  return /^[\s\p{Cf}]*[=+\-@＝＋－＠\t\r\n]/u.test(value) ? "'" + value : value;
}

// Adding that prefix may make two distinct names identical, or push a
// name or field past the parser limit. Never publish an ambiguous CSV.
export function csvIssue({headers, rows}) {
  const names = headers.map(protectedText);
  if (new Set(names).size !== names.length)
    return "Protecting formulas would give two columns the same CSV name. Download JSON to keep both names or deselect one column.";
  if (names.some(name => name.length > 80))
    return "Protecting formulas would make a CSV column name longer than 80 characters. Download JSON to keep the original name.";
  if (rows.some(row => row.some(value => value.length === 32768 && protectedText(value).length > 32768)))
    return "Protecting formulas would make a CSV cell longer than 32,768 characters. Download JSON to keep its full text.";
  return "";
}
function quote(value) {
  return '"' + protectedText(value).replaceAll('"', '""') + '"';
}
export function csv({headers, rows}) {
  const issue = csvIssue({headers, rows});
  if (issue) throw new Error(issue);
  return "\uFEFF" + [headers, ...rows].map(row => row.map(quote).join(",")).join("\r\n") + "\r\n";
}
