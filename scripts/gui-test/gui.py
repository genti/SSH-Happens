#!/usr/bin/env python3
"""Mouse, keyboard and screenshots on an Xvfb display, to try the GUI. See gui.sh."""
import ctypes as C, ctypes.util as U, os, sys, time, zlib, struct
X=C.CDLL(U.find_library("X11")); T=C.CDLL(U.find_library("Xtst"))
X.XOpenDisplay.restype=C.c_void_p; d=C.c_void_p(X.XOpenDisplay(os.environ.get("GUI_DISPLAY",":99").encode()))
if not d: raise SystemExit("no display: run gui.sh start first")
FB=os.path.join(os.environ.get("GUI_DIR","/tmp/rsm-gui-test"),"fb","Xvfb_screen0")
X.XKeysymToKeycode.restype=C.c_ubyte; X.XKeysymToKeycode.argtypes=[C.c_void_p,C.c_ulong]
X.XkbKeycodeToKeysym.restype=C.c_ulong; X.XkbKeycodeToKeysym.argtypes=[C.c_void_p,C.c_ubyte,C.c_int,C.c_int]
def flush(): X.XFlush(d); time.sleep(0.02)
def kc(ks): return X.XKeysymToKeycode(d,ks)
def press(code,down): T.XTestFakeKeyEvent(d,code,int(down),0); flush()
NAMES={"Return":0xff0d,"Tab":0xff09,"Escape":0xff1b,"BackSpace":0xff08,"Down":0xff54,"Up":0xff52,"Left":0xff51,"Right":0xff53,"Control":0xffe3,"Shift":0xffe1,"F2":0xffbf,"Delete":0xffff,"End":0xff57,"Home":0xff50}
def key(spec):
    parts=spec.split("+"); mods=[kc(NAMES[m]) for m in parts[:-1]]
    last=parts[-1]; code=kc(NAMES.get(last) or ord(last))
    for m in mods: press(m,1)
    press(code,1); press(code,0)
    for m in reversed(mods): press(m,0)
def typ(text):
    for ch in text:
        ks=ord(ch); code=kc(ks); shift=X.XkbKeycodeToKeysym(d,code,0,0)!=ks
        if shift: press(kc(0xffe1),1)
        press(code,1); press(code,0)
        if shift: press(kc(0xffe1),0)
def move(x,y): T.XTestFakeMotionEvent(d,-1,int(x),int(y),0); flush()
def button(b,down): T.XTestFakeButtonEvent(d,b,int(down),0); flush()
def click(x,y,b=1): move(x,y); button(b,1); button(b,0)
def size(w,h):
    """Resizes the app window (without a window manager nothing else would)."""
    X.XDefaultRootWindow.restype=C.c_ulong; X.XDefaultRootWindow.argtypes=[C.c_void_p]
    X.XQueryTree.argtypes=[C.c_void_p,C.c_ulong,C.POINTER(C.c_ulong),C.POINTER(C.c_ulong),C.POINTER(C.POINTER(C.c_ulong)),C.POINTER(C.c_uint)]
    X.XFetchName.argtypes=[C.c_void_p,C.c_ulong,C.POINTER(C.c_char_p)]
    X.XResizeWindow.argtypes=[C.c_void_p,C.c_ulong,C.c_uint,C.c_uint]
    r,p,kids,n,name=C.c_ulong(),C.c_ulong(),C.POINTER(C.c_ulong)(),C.c_uint(),C.c_char_p()
    X.XQueryTree(d,X.XDefaultRootWindow(d),C.byref(r),C.byref(p),C.byref(kids),C.byref(n))
    for i in range(n.value):
        if X.XFetchName(d,kids[i],C.byref(name)) and name.value==b"SSH Happens":
            X.XResizeWindow(d,kids[i],w,h); flush()
def shot(path):
    raw=open(FB,"rb").read()
    h=struct.unpack(">25I",raw[:100]); off=h[0]+h[19]*12; w,ht,bpl=h[4],h[5],h[12]
    rows=bytearray()
    for y in range(ht):
        line=raw[off+y*bpl:off+y*bpl+w*4]; rgb=bytearray(w*3)
        rgb[0::3]=line[2::4]; rgb[1::3]=line[1::4]; rgb[2::3]=line[0::4]
        rows+=b"\0"+rgb
    def chunk(t,b): return struct.pack(">I",len(b))+t+b+struct.pack(">I",zlib.crc32(t+b))
    open(path,"wb").write(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",w,ht,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(bytes(rows),6))+chunk(b"IEND",b""))
i=1; a=sys.argv
while i<len(a):
    c=a[i]
    if c=="key": key(a[i+1]); i+=2
    elif c=="type": typ(a[i+1]); i+=2
    elif c=="down": press(kc(NAMES[a[i+1]]),1); i+=2
    elif c=="up": press(kc(NAMES[a[i+1]]),0); i+=2
    elif c=="move": move(int(a[i+1]),int(a[i+2])); time.sleep(0.2); move(int(a[i+1])+1,int(a[i+2])); i+=3
    elif c=="click": click(int(a[i+1]),int(a[i+2])); i+=3
    elif c=="rclick": click(int(a[i+1]),int(a[i+2]),3); i+=3
    elif c=="mclick": click(int(a[i+1]),int(a[i+2]),2); i+=3
    elif c=="dbl": click(int(a[i+1]),int(a[i+2])); click(int(a[i+1]),int(a[i+2])); i+=3
    elif c=="drag":
        x1,y1,x2,y2=map(int,a[i+1:i+5]); move(x1,y1); button(1,1)
        for s in range(1,11): move(x1+(x2-x1)*s/10,y1+(y2-y1)*s/10); time.sleep(0.05)
        time.sleep(0.2); button(1,0); i+=5
    elif c=="size": size(int(a[i+1]),int(a[i+2])); time.sleep(0.8); i+=3
    elif c=="sleep": time.sleep(float(a[i+1])); i+=2
    elif c=="shot": time.sleep(0.4); shot(a[i+1]); i+=2
    else: raise SystemExit("unknown "+c)
