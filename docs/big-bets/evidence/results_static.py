RUN = """git switch big-bets/job-06        # never pushed; last commit in STATUS.md
# 1. the app (reader keys N . ,)
cargo build --release -p inkreel
# 2. read a book's pages (job 1's helper), then make its spoken edition
python tools/inkreel-translate/inkreel_translate.py read BOOK.cbz --work W
python tools/inkreel-translate/inkreel_translate.py translate BOOK.cbz --work W   # English lines
python tools/inkreel-narrate/inkreel_narrate.py W PAGES_FOLDER \\
    --describe SmolVLM-500M-Instruct \\
    --out ~/.local/share/inkreel/profiles/1/narrations/<book fingerprint>/narration.json
# 3. open the book from Local in Inkreel, press N. Speech needs speech-dispatcher (spd-say) installed,
#    or INKREEL_SPEAK=/path/to/program (gets the text on stdin).
# the measurement:  python big-bets/jobs/06/score.py big-bets/jobs/06/heldout/local/narration.json"""
LIC = ("Inkreel links no speech code. It starts <code>spd-say</code>, the command of Speech Dispatcher, the speech service the reader's Linux already has and Orca speaks through "
 "(daemon and spd-say GPL-2+, client library LGPL-2.1+, read from the Debian copyright file of version 0.12.0 on this machine, not from the upstream repository). It is run as a separate program the distribution installs, not shipped and not linked. "
 "The default voice behind it here was eSpeak NG (GPL-3+): the system's, not ours. No voice ships with Inkreel in this design. "
 "Picture descriptions: SmolVLM-500M-Instruct, Apache-2.0 by its model card on Hugging Face (card read this round only as far as the licence tag; its training data was not checked). "
 "Test pages: Give My Regards to Black Jack © Shuho Sato, free to adapt with credit (densho810.com/free). "
 "Not checked this round: any bundled voice (Piper, Kokoro); both lean on eSpeak NG's GPL word-to-sound code in their usual builds, which would need settling before shipping one.")
