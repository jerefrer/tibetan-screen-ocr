# Command line

```sh
tibetan-screen-ocr ocr [--wylie] [--join-lines] [--format text|json] \
    [--model-dir DIR | --model FILE --mmproj FILE] <image>...
```

- Prints the text of each image, in order, separated by a blank line. Images are inverted if dark and
  upscaled before OCR, as the model needs.
- `--wylie`: Extended Wylie instead of Tibetan Unicode. `--join-lines`: one line per image.
- `--format json`: one JSON report with each file's text, error, timing and preprocessing (used by the bench).
- The model folder must hold exactly one text model and one `*mmproj*` vision encoder `.gguf` file.
  Default: the platform data folder (`~/Library/Application Support/tibetan-screen-ocr/models` on macOS);
  if the app downloaded a model there (`active.json` names its version folder), that version is used.
- The OCR server starts for the run and stops at the end. It listens on 127.0.0.1 only, with a random API
  key. Its log is in the platform cache folder (`~/Library/Caches/tibetan-screen-ocr/llama-server.log`).

| Environment variable | Effect |
|---|---|
| `TSO_MODEL_DIR` | Model folder (same as `--model-dir`) |
| `TSO_LLAMA_SERVER` | Path of the `llama-server` binary; when set, no other location is tried |
| `TSO_GPU_LAYERS` | Layers on the GPU (default: all on Apple Silicon, none elsewhere; `0` forces CPU) |

Exit codes: `0` every image was read (an image without Tibetan text prints nothing and a note on stderr),
`1` an image could not be read or the engine failed, `2` wrong arguments.
