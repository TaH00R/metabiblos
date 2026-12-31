// Converts one book. The page ends this worker to cancel, or to let go of the book.
import init, { Converted, page_style, theme_list } from "./converter/metabiblos_web.js";

const ready = init();
let book = null;

const answers = {
  async convert({ file, name }) {
    const bytes = new Uint8Array(await file.arrayBuffer());
    book = new Converted(bytes, name, (phase, fraction) => postMessage({ phase, fraction }));
    return { ...JSON.parse(book.summary()), themes: JSON.parse(theme_list()) };
  },
  page: ({ theme }) => book.page(theme),
  style: ({ theme }) => JSON.parse(page_style(theme)),
  picture: ({ picture }) => ({ bytes: book.picture(picture), type: book.picture_type(picture) }),
  document: () => book.document(),
  download: ({ theme, format }) => ({ bytes: book.download(theme, format), name: book.file_name(format) }),
};

addEventListener("message", async ({ data }) => {
  try {
    await ready;
    const value = await answers[data.ask](data);
    postMessage({ id: data.id, value }, value?.bytes ? [value.bytes.buffer] : []);
  } catch (e) {
    let error = { code: "FAILED", message: "This book could not be converted: the converter stopped on something in the file." };
    try {
      if (typeof e === "string") error = JSON.parse(e);
    } catch {
      // Not one of the converter's own errors.
    }
    postMessage({ id: data.id, error });
  }
});
