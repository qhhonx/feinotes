
export function downloadQuietFile(name, bytes, mime) {
  const url = URL.createObjectURL(new Blob([bytes], {type: mime}));
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = name;
  try { anchor.click(); }
  finally { setTimeout(() => URL.revokeObjectURL(url), 1000); }
}
