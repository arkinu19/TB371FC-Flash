"""Stage one complete TB371FC EDL release. No upload, device access or credentials."""
import argparse, hashlib, json, re
from pathlib import Path
from zipfile import ZipFile

def require(ok, msg):
    if not ok:
        raise ValueError(msg)

def token(s, limit):
    return (len(s) <= limit and '..' not in s and
            re.fullmatch(r'[a-zA-Z0-9][a-zA-Z0-9._-]*[a-zA-Z0-9]', s))

# Name and 4096-byte sectors of every image Flash writes in a force update. The
# places are fixed in the app, so a package needs exactly these sizes.
FORCE_ROOT = 'tb371fc-force49'
FORCE_IMAGES = dict([(f'super_qfil_{i}.img', 393216) for i in range(2, 9)] + [
    ('super_qfil_9.img', 149772), ('super_qfil_1.img', 99), ('recovery.img', 25600), ('dtbo.img', 6144),
    ('boot.img', 24576), ('vbmeta_system.img', 1), ('vbmeta.img', 16)])

def signed_part(data):
    """The bytes of a vbmeta image that count for ro.boot.vbmeta.digest."""
    require(data[:4] == b'AVB0', 'Invalid vbmeta image')
    end = 256 + int.from_bytes(data[12:20], 'big') + int.from_bytes(data[20:28], 'big')
    require(256 < end <= len(data), 'Invalid vbmeta image')
    return data[:end]

def force(z, folder):
    """Hashes for the list, read from the images in the package."""
    images = {}
    for name, sectors in FORCE_IMAGES.items():
        require(z.getinfo(folder + name).file_size == sectors * 4096, f'Wrong size: {name}')
        with z.open(folder + name) as f:
            images[name] = hashlib.file_digest(f, 'sha256').hexdigest()
    both = b''.join(signed_part(z.read(folder + n)) for n in ('vbmeta.img', 'vbmeta_system.img'))
    return dict(images=images, vbmeta_digest=hashlib.sha256(both).hexdigest())

def stage(src, dest, title, lun, program, patch):
    require(token(src.name, 140) and src.suffix == '.zip', 'Use a simple ASCII .zip filename')
    require(0 < src.stat().st_size <= 32 << 30, 'Unsupported package size')
    require(0 < len(title) <= 80 and title.isprintable() and title.strip()==title, 'Invalid title')
    with ZipFile(src) as z:
        names = [n for n in z.namelist() if '/image/' in n and not n.endswith('/')]
        roots = {n.split('/image/')[0] for n in names}
        require(len(roots)==1, 'Expected one EDL image folder. Android OTA ZIPs are not EDL packages.')
        root = roots.pop()
        require(token(root,80), 'Invalid EDL folder')
        files = {n.split('/image/')[1] for n in names}
        require(len(files)==len(names), 'Duplicate entries')
        item = dict(title=title, model='TB371FC', root=root, file=src.name, size=src.stat().st_size, parts=[])
        full = {f'{s}{i}.xml' for s in ['rawprogram','patch'] for i in range(6)}
        if full <= files:
            require(not program and not patch and 'bases_manifest.json' not in files,'Ambiguous full package')
            item['kind']='edl_full'
            if lun:
                item['boot_lun']=1
        elif root == FORCE_ROOT:
            require(not lun and not program and not patch, 'A force update has fixed places')
            require({'rawprogram_force49.xml', *FORCE_IMAGES} <= files, 'Incomplete force package')
            item.update(kind='edl_force49', **force(z, root+'/image/'))
        elif 'bases_manifest.json' in files:
            require(not lun and not program and not patch, 'Multi-base deltas cannot override routing')
            item['kind']='edl_delta'
            bases=json.loads(z.read(root+'/image/bases_manifest.json'))['bases']
            require(bases and all(row['xml'] in files for row in bases.values()),'Missing base XML')
        else:
            require(not (files & (full-{'patch4.xml'})), 'Incomplete full package')
            require(not re.fullmatch(r'rawprogram[_-]*(?:[0-9]*|(?:kernel|ksu|stock).*)\.xml',program,re.I),'Reserved XML name')
            require(not lun and program in files and re.fullmatch(r'rawprogram[a-zA-Z0-9_-]*\.xml',program),
                    'Use --program for a single-route EDL update')
            require(not patch or 'patch4.xml' in files,'Missing patch4.xml')
            item.update(kind='edl_update',programs=[program]+(['patch4.xml'] if patch else []))
        require(z.testzip() is None, 'ZIP CRC failed')
    dest.mkdir(parents=True, exist_ok=False)
    with src.open('rb') as f:
        remaining=item['size']
        while remaining:
            n=min(remaining,1<<30)
            name=src.name if item['size']<=1<<30 else f'{src.name}.{len(item["parts"])+1:03}'
            h=hashlib.sha256()
            with (dest/name).open('xb') as out:
                while n:
                    block=f.read(min(n,4<<20))
                    require(block,'Short read')
                    out.write(block)
                    h.update(block)
                    n-=len(block)
                    remaining-=len(block)
            item['parts'].append(h.hexdigest())
        require(not f.read(1),'ZIP changed')
    (dest/'tb371fc-flash-v1.json').write_text(json.dumps(dict(schema=1,device='TB371FC',packages=[item]),
        indent=2,ensure_ascii=False)+'\n',encoding='utf8')
    print(item['kind'],name,len(item['parts']),'part(s)')

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive',type=Path)
    parser.add_argument('out',type=Path)
    parser.add_argument('--title',required=True)
    parser.add_argument('--boot-lun-one',action='store_true')
    parser.add_argument('--program',default='')
    parser.add_argument('--patch4',action='store_true')
    args=parser.parse_args()
    stage(args.archive,args.out,args.title,args.boot_lun_one,args.program,args.patch4)
