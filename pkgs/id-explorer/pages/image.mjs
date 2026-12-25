import {allowedAttrs} from "./schema.mjs";

// Image input always crosses a raster boundary. Embed a still frame, without
// source metadata or a reference to somebody's device or hosting provider.
export async function imageSource(file) {
  if (file.size > 12 * 1024 * 1024) throw new Error("Choose an image smaller than 12 MB.");
  const bytes = new Uint8Array(await file.slice(0, 12).arrayBuffer());
  const sig = String.fromCharCode(...bytes);
  if (!sig.startsWith("\x89PNG\r\n\x1a\n") && !sig.startsWith("\xff\xd8\xff") &&
      !(sig.startsWith("RIFF") && sig.slice(8) === "WEBP")) {
    throw new Error("Choose a PNG, JPEG or WebP image.");
  }
  const image = await createImageBitmap(file);
  const canvas = document.createElement("canvas");
  try {
    if (image.width * image.height > 40_000_000) throw new Error("Choose an image under 40 megapixels.");
    const context = canvas.getContext("2d");
    for (const edge of [1440, 1024, 768, 512, 320]) {
      const scale = Math.min(1, edge / Math.max(image.width, image.height));
      canvas.width = Math.max(1, Math.round(image.width * scale));
      canvas.height = Math.max(1, Math.round(image.height * scale));
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      if (edge === 1440 && file.type !== "image/jpeg") {
        const png = canvas.toDataURL("image/png");
        if (allowedAttrs("image", {src:png})) return png;
      }
      context.globalCompositeOperation = "destination-over";
      context.fillStyle = "white";
      context.fillRect(0, 0, canvas.width, canvas.height);
      const jpeg = canvas.toDataURL("image/jpeg", 0.78);
      if (allowedAttrs("image", {src:jpeg})) return jpeg;
    }
    throw new Error("This image is too large. Try a smaller crop.");
  } finally {
    canvas.width = canvas.height = 0;
    image.close();
  }
}
