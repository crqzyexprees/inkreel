# Lines plus dot recipe: the trial that failed its gate

`ldr.py` is the reference coder and decoder (Python, needs numpy, opencv, pillow, pillow-avif-plugin).
`held.py` is the held-out measurement against AVIF, JPEG XL, WebP and JPEG at equal SSIM.
It did not reach 1.5 times smaller than AVIF on real pages, so Inkreel ships lossless
JPEG XL repacking instead (`app/src/books/repack.rs`). Kept here so the result can be re-run.

    pip install numpy opencv-python-headless pillow pillow-avif-plugin pillow-jxl-plugin scikit-image
    python3 ldr.py enc page.jpg page.ldr 60 && python3 ldr.py dec page.ldr back.png
