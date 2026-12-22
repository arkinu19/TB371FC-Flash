"""Offline TB371FC package maker. Only an explicit UI confirmation can sign."""

import base64, ctypes as C, hashlib, json, os, queue, re, subprocess, sys, tempfile, threading
from pathlib import Path
from tkinter import Tk, StringVar, filedialog, messagebox, ttk
from zipfile import ZipFile
import build as edl
import prepare_test as prep
from discover import discover

HOME = (
    Path(sys.executable if getattr(sys, "frozen", False) else __file__).resolve().parent
)
OUTPUT = HOME / "packages" / "Test-Kernels"
CONFIG = HOME / "KernelMaker.json"
NAMES = {
    "nonroot": "논루팅",
    "ksunext": "KernelSU Next",
    "ksu": "KernelSU",
    "stock": "Original",
}


def roots():
    try:
        saved = Path(json.loads(CONFIG.read_text(encoding="utf8"))["root"])
        if saved.is_dir():
            return saved
    except (OSError, ValueError, TypeError, KeyError):
        pass
    for parent in [HOME, *HOME.parents]:
        for d in (parent / "work", parent):
            if any(p.is_dir() for p in d.glob("kernel-v[0-9]*")):
                return d
    return HOME / "work"


def sign(body):
    # Open the existing non-exportable kernel index key. Never create a key.
    lib = C.WinDLL("ncrypt.dll")
    handle = C.c_void_p
    provider, key = handle(), handle()
    size = C.c_uint32()

    def ok(code):
        if code:
            raise RuntimeError(
                f"Windows 서명 키를 사용할 수 없습니다. 기존 커널 서명 계정을 확인하세요. (0x{code & 0xffffffff:08X})"
            )

    try:
        ok(
            lib.NCryptOpenStorageProvider(
                C.byref(provider), "Microsoft Software Key Storage Provider", 0
            )
        )
        ok(
            lib.NCryptOpenKey(
                provider, C.byref(key), "TB371FC-OneUI9-KernelIndex-QA07", 0, 0
            )
        )
        public = C.create_string_buffer(1024)
        ok(
            lib.NCryptExportKey(
                key, None, "RSAPUBLICBLOB", None, public, len(public), C.byref(size), 0
            )
        )
        if public.raw[: size.value] != (edl.HERE / "kernel-public.blob").read_bytes():
            raise ValueError("Flash에 등록된 공개키와 일치하지 않습니다.")
        digest = hashlib.sha256(body).digest()
        algorithm = C.c_wchar_p("SHA256")
        sig = C.create_string_buffer(384)
        ok(
            lib.NCryptSignHash(
                key,
                C.byref(algorithm),
                digest,
                len(digest),
                sig,
                len(sig),
                C.byref(size),
                2,
            )
        )
        return body + base64.b64encode(sig.raw[: size.value]) + b"\n"
    finally:
        for h in (key, provider):
            if h.value:
                lib.NCryptFreeObject(h)


def destination(row):
    return OUTPUT / f"{row['family']}-{row['build']}-{row['base']}-{row['target'][:12]}"


def verify(folder, row):
    doc = json.loads((folder / "tb371fc-flash-v1.json").read_bytes())
    (entry,) = doc["packages"]
    index = edl.targets(doc["kernel_index"].encode("ascii"), False)
    number, sha, size, images = index[row["base"], row["family"]]
    line = doc["kernel_index"].splitlines()[1].split("|")
    edl.check(
        len(index) == 1
        and line[4] == row["target"]
        and entry["variant"] == row["family"]
        and entry["build"] == number == row["build"]
        and entry["kota_sha256"] == sha,
        "패키지 빌드 정보 불일치",
    )
    edl.check(
        re.fullmatch(r"[A-Za-z0-9_-]+\.zip", entry["file"])
        and re.fullmatch(r"[A-Za-z0-9_-]+", entry["root"]),
        "잘못된 파일명",
    )
    part = folder / (entry["file"] + ".001")
    edl.check(
        part.stat().st_size == entry["size"]
        and [edl.sha(part.read_bytes())] == entry["parts"],
        "ZIP 해시 불일치",
    )
    base = row["base"]
    prefix = entry["root"] + "/image/"
    names = [f"{label}_{base}.img" for label, _, _ in edl.LAYOUT]
    with ZipFile(part) as z:
        edl.check(
            len(z.namelist()) == 3
            and z.read(prefix + f"rawprogram_kernel_{base}.xml") == edl.xml(names),
            "XML 불일치",
        )
        for name, h, (_, _, sectors) in zip(names, images, edl.LAYOUT, strict=True):
            edl.check(
                z.getinfo(prefix + name).file_size == 4096 * sectors
                and edl.sha(z.read(prefix + name)) == h,
                "이미지 불일치",
            )
    return folder


def make(row, status, signer=sign):
    base, family, num, ver = row["base"], row["family"], row["build"], row["version"]
    if (
        row["error"]
        or family not in NAMES
        or base not in prep.SOURCES
        or not 0 < num < 2**32
    ):
        raise ValueError("빌드 정보를 확인하세요.")
    OUTPUT.mkdir(parents=True, exist_ok=True)
    final = destination(row)
    if final.exists():
        return verify(final, row)
    if edl.sha((Path(row["path"]) / "receipt.json").read_bytes()) != row["receipt_sha"]:
        raise ValueError("검색 이후 검증 정보가 변경됐습니다. 다시 검색하세요.")
    with tempfile.TemporaryDirectory(dir=OUTPUT, prefix=".making-") as tmp:
        stage = Path(tmp) / "input"
        status("이미지 크기와 SHA-256 확인 중")
        prep.prepare(Path(row["path"]), stage, base, family, num, ver, 3)
        body = (stage / "index.txt").read_bytes()
        if body.decode("ascii").splitlines()[1].split("|")[4] != row["target"]:
            raise ValueError("검색 이후 파일이 변경됐습니다. 다시 검색하세요.")
        status("Windows 커널 목록 서명 중")
        (stage / "kernel_manifest.kmi").write_bytes(signer(body))
        folder = Path(tmp) / "package"
        status("Flash용 EDL 패키지 생성 중")
        edl.build(stage, folder, family, num, stage / f"TB371FC-{family}.kota", display_version=row.get("display_version"))
        status("서명, ZIP, 이미지 및 XML 재검증 중")
        verify(folder, row)
        folder.rename(final)
    return final


class App:
    def __init__(self, w):
        self.w = w
        w.title("TB371FC  ·  Kernel Maker")
        w.geometry("930x620")
        scale = max(1, w.winfo_fpixels("1i") / 96)
        w.geometry(
            f"{min(int(930*scale),w.winfo_screenwidth()-30)}x{min(int(620*scale),w.winfo_screenheight()-90)}"
        )
        w.minsize(760, 510)
        w.configure(bg="#f3f6fb")
        style = ttk.Style()
        style.theme_use("clam")
        style.configure(
            ".", font=("맑은 고딕", 10), background="#f3f6fb", foreground="#192c43"
        )
        style.configure(
            "Treeview",
            rowheight=int(34 * scale),
            background="white",
            fieldbackground="white",
            borderwidth=0,
        )
        style.map(
            "Treeview",
            background=[("selected", "#d6e9ff")],
            foreground=[("selected", "#103e80")],
        )
        style.configure(
            "Treeview.Heading",
            padding=7,
            font=("맑은 고딕", 10, "bold"),
            background="#e3eaf4",
        )
        style.configure("TButton", padding=(12, 7), background="#e3ebf5", borderwidth=0)
        style.configure(
            "Go.TButton",
            background="#185ab6",
            foreground="white",
            font=("맑은 고딕", 10, "bold"),
        )
        style.map(
            "Go.TButton", background=[("disabled", "#91a3ba"), ("active", "#10488e")]
        )
        self.q = queue.Queue()
        self.busy = False
        self.items = []
        self.root = StringVar(value=str(roots()))
        self.detail = StringVar()
        self.status = StringVar()

        def bar():
            frame = ttk.Frame(w)
            frame.pack(fill="x", padx=22, pady=5)
            return frame

        top = bar()
        ttk.Label(top, text="테스트 커널 제작", font=("맑은 고딕", 19, "bold")).pack(
            side="left", pady=9
        )
        ttk.Label(top, text="TB371FC   /   EDL", foreground="#185ab6").pack(
            side="right"
        )
        loc = bar()
        self.pick = ttk.Button(loc, text="폴더 선택", command=self.browse)
        self.pick.pack(side="right")
        self.refresh = ttk.Button(loc, text="다시 검색", command=self.scan)
        self.refresh.pack(side="right", padx=6)
        ttk.Entry(loc, textvariable=self.root, state="readonly").pack(
            side="left", fill="x", expand=True, ipady=6
        )
        panel = ttk.Frame(w)
        panel.pack(fill="both", expand=True, padx=22, pady=9)
        tree = self.tree = ttk.Treeview(
            panel,
            columns=("release", "family", "build", "base", "state"),
            show="headings",
            selectmode="browse",
            height=6,
        )
        for key, title, width in zip(
            tree["columns"],
            ["버전 / 폴더", "커널 종류", "빌드", "설치 기반", "상태"],
            [205, 175, 90, 95, 150],
        ):
            tree.heading(key, text=title)
            tree.column(key, width=width, anchor="center")
        scroll = ttk.Scrollbar(panel, command=tree.yview)
        tree.configure(yscrollcommand=scroll.set)
        scroll.pack(side="right", fill="y")
        tree.pack(fill="both", expand=True)
        tree.bind("<<TreeviewSelect>>", lambda e: self.select())
        ttk.Label(bar(), textvariable=self.detail, wraplength=740, justify="left").pack(
            anchor="w"
        )
        self.progress = ttk.Progressbar(bar(), mode="indeterminate")
        self.progress.pack(fill="x")
        ttk.Label(
            bar(), textvariable=self.status, foreground="#185ab6", wraplength=740
        ).pack(anchor="w")
        bottom = bar()
        self.go = ttk.Button(
            bottom,
            text="서명 및 패키지 만들기",
            style="Go.TButton",
            command=self.create,
        )
        self.go.pack(side="right", pady=8)
        self.launch = ttk.Button(
            bottom, text="Flash에서 열기", command=lambda: self.open(True)
        )
        self.launch.pack(side="right", padx=7)
        self.folder = ttk.Button(
            bottom, text="결과 폴더", command=lambda: self.open(False)
        )
        self.folder.pack(side="left")
        w.protocol("WM_DELETE_WINDOW", self.close)
        w.after(80, self.poll)
        self.scan()

    def close(self):
        if not self.busy:
            self.w.destroy()
        else:
            self.status.set("작업을 마친 후 닫아 주세요.")

    def browse(self):
        path = filedialog.askdirectory(
            title="테스트 커널 상위 폴더 선택", initialdir=self.root.get()
        )
        if path:
            self.root.set(str(Path(path)))
            try:
                CONFIG.write_text(
                    json.dumps({"root": self.root.get()}), encoding="utf8"
                )
            except OSError:
                pass
            self.scan()

    def run(self, kind, job):
        self.busy = True
        self.progress.start(12)
        self.select()

        def worker():
            try:
                self.q.put((kind, job()))
            except Exception as exc:
                self.q.put(("error", str(exc)))

        threading.Thread(target=worker, daemon=True).start()

    def scan(self):
        path = Path(self.root.get())
        self.status.set("커널 폴더 검색 중")
        self.tree.delete(*self.tree.get_children())
        self.items = []
        self.run("rows", lambda: discover(path) if path.is_dir() else [])

    def current(self):
        sel = self.tree.selection()
        return self.items[int(sel[0])] if sel else None

    def select(self):
        row = self.current()
        valid = bool(row and not row["error"])
        done = valid and (destination(row) / "tb371fc-flash-v1.json").is_file()
        for button, enable in [
            (self.go, valid and not done),
            (self.launch, done),
            (self.folder, done),
            (self.pick, True),
            (self.refresh, True),
        ]:
            button.configure(state="normal" if enable and not self.busy else "disabled")
        self.tree.configure(selectmode="none" if self.busy else "browse")
        self.detail.set(
            (str(row["path"]) + "\n" + str(row["error"] or row["version"]))
            if row
            else "커널을 선택하세요."
        )

    def create(self):
        row = self.current()
        if not row or self.busy:
            return
        if messagebox.askokcancel(
            "서명 및 제작 확인",
            f"{('V'+str(row['display_version'])) if row.get('display_version') else row['label']}  ·  {NAMES.get(row['family'],row['family'])}  #{row['build']}  ·  {row['base']}\n{row['path']}\n\nAVB 검증을 마친 신뢰할 수 있는 빌드인지 확인하세요.\n기존 Windows 키로 목록을 서명하고 패키지를 만듭니다.\n기기에 기록하지 않습니다.",
        ):
            self.run("made", lambda: make(row, lambda s: self.q.put(("status", s))))

    def open(self, flash):
        row = self.current()
        if row:
            self.run(
                "launch" if flash else "folder", lambda: verify(destination(row), row)
            )

    def poll(self):
        try:
            while True:
                kind, value = self.q.get_nowait()
                if kind == "status":
                    self.status.set(value)
                    continue
                self.busy = False
                self.progress.stop()
                if kind == "rows":
                    self.items = sorted(
                        value,
                        key=lambda r: (
                            bool(r["error"]),
                            -int(r["build"] or 0),
                            r["label"],
                        ),
                    )
                    for i, r in enumerate(self.items):
                        state = (
                            "확인 필요"
                            if r["error"]
                            else (
                                "제작 완료"
                                if (destination(r) / "tb371fc-flash-v1.json").is_file()
                                else "제작 가능"
                            )
                        )
                        self.tree.insert(
                            "",
                            "end",
                            iid=str(i),
                            values=(
                                f"V{r['display_version']}" if r.get("display_version") else r["label"],
                                NAMES.get(r["family"], r["family"]),
                                f"#{r['build']}" if r["build"] else "—",
                                r["base"],
                                state,
                            ),
                        )
                    if self.items:
                        self.tree.selection_set("0")
                    self.status.set(
                        f"커널 {len(value)}개 발견   ·   패키지 제작만 진행하며 기기에 기록하지 않습니다."
                        if value
                        else "커널을 찾지 못했습니다. 폴더 선택에서 커널 상위 폴더를 지정하세요."
                    )
                elif kind == "made":
                    self.tree.set(self.tree.selection()[0], "state", "제작 완료")
                    self.status.set(
                        f"제작 완료  ·  {value.name}  ·  Flash에서 열기를 누르세요."
                    )
                elif kind == "launch":
                    subprocess.Popen(
                        [str(HOME / "TB371FC-Flash.exe"), "--test-dir=" + str(value)],
                        cwd=HOME,
                    )
                    self.status.set("Flash에서 대상 커널을 확인하세요.")
                elif kind == "folder":
                    os.startfile(value)
                elif kind == "error":
                    self.status.set("작업 중단  ·  입력 파일과 서명 환경을 확인하세요.")
                    messagebox.showerror("커널 제작 도구", value)
                self.select()
        except queue.Empty:
            pass
        except Exception as exc:
            messagebox.showerror("커널 제작 도구", str(exc))
        self.w.after(100, self.poll)


if __name__ == "__main__":
    try:
        C.windll.shcore.SetProcessDpiAwareness(1)
    except Exception:
        pass
    if sys.stdout is None:
        sys.stdout = open(os.devnull, "w")
    win = Tk()
    app = App(win)
    if "--ui-smoke" in sys.argv:

        def smoke():
            if app.busy:
                win.after(100, smoke)
                return
            (HOME / "maker-smoke.json").write_text(
                json.dumps(
                    [app.root.get(), app.tree.get_children(), app.items],
                    ensure_ascii=False,
                ),
                encoding="utf8",
            )
            win.destroy()

        win.after(400, smoke)
    win.mainloop()
