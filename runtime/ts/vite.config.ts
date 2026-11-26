import { defineConfig } from "vite";

export default defineConfig({
  build: {
    lib: {
      entry: "src/index.ts",
      formats: ["es"],
      fileName: "index",
    },
    // Generated code imports the runtime unminified, so its stack traces stay readable.
    minify: false,
    target: "es2022",
  },
});
