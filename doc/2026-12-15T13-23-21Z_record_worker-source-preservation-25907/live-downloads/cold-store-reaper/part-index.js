const HTML = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Privacy Policy — Cold Store Reaper</title>
<style>body{font-family:system-ui,sans-serif;max-width:42em;margin:2em auto;padding:0 1em;line-height:1.55;color:#111}h1{font-size:1.5em}h2{font-size:1.1em;margin-top:1.6em}small{color:#555}</style>
</head>
<body>
<h1>Privacy Policy — Cold Store Reaper</h1>
<p><small>Effective October 25, 2026. Operator: Drewry Pope (the "operator"). Contact: drewrypope@gmail.com</small></p>

<h2>What this app is</h2>
<p>Cold Store Reaper is a personal automation tool operated by a single user, its owner,
to archive that owner's own files into that owner's own Google Drive and to restore them
on request. It is not offered to the public and has no other users.</p>

<h2>What it accesses</h2>
<p>Through the Google Drive API, using only the <code>drive.file</code> scope, the app
accesses files that it itself created in the owner's Google Drive, together with the file
metadata needed to operate (names, sizes, checksums, and file identifiers). The scope does
not give the app access to any other files in the account.</p>

<h2>You sent us things; we have them now</h2>
<p>The files the app handles are the owner's own files, sent by the owner to the owner's
own storage. They remain in the owner's Google Drive account, under the owner's control,
and are processed on machines the owner operates. The app contains no feature that
transmits file contents to any third party.</p>

<h2>The extent of this policy</h2>
<p>This policy makes no promise that the law does not require. Where the law requires
something, the operator complies with the law. Where it does not, this document commits
to nothing beyond the factual description above.</p>

<h2>Google API services</h2>
<p>Cold Store Reaper's use and transfer of information received from Google APIs will
adhere to the Google API Services User Data Policy, including the Limited Use
requirements.</p>

<h2>Changes</h2>
<p>If this document changes, the changed version will be posted at this address. The
version posted here is the version in effect.</p>
</body>
</html>
`;
export default { async fetch(request) { return new Response(HTML, { headers: { 'content-type': 'text/html; charset=utf-8' } }); } };
