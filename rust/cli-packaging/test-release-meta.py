import datetime, importlib.util, pathlib, unittest
spec=importlib.util.spec_from_file_location('release_meta',pathlib.Path(__file__).with_name('release_meta.py'))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
SHA='0123456789abcdef0123456789abcdef01234567'
EPOCH=int(datetime.datetime(2026,12,29,tzinfo=datetime.timezone.utc).timestamp())
class Meta(unittest.TestCase):
    def test_preview(self):
        x=m.metadata(SHA,EPOCH,2)
        self.assertEqual(x['version'],'2026.12.29+g0123456')
        self.assertEqual(x['debian_version'],'2026.12.29.2+g0123456-1')
        self.assertEqual(x['arch_version'],'2026.12.29.2.g0123456-1')
        self.assertIsNone(x['release_tag'])
    def test_tag(self):
        x=m.metadata(SHA,EPOCH,tag='siq-pack-v2027.01.01.12')
        self.assertEqual(x['version'],'2027.01.01+g0123456')
        self.assertEqual(x['sequence'],12)
    def test_order(self):
        m.check_tag_order('siq-pack-v2026.12.29.10',['siq-pack-v2026.12.29.9','siq-pack-v2026.12.29.10','siq-pack-v2026.12.28.99','linux-v2026.12.29.99'])
        with self.assertRaises(ValueError):
            m.check_tag_order('siq-pack-v2026.12.29.9',['siq-pack-v2026.12.29.10'])
        with self.assertRaises(ValueError):
            m.check_tag_order('siq-pack-v2026.12.29.99',['siq-pack-v2026.12.30.1'])
        m.check_tag_order('siq-pack-v2026.12.30.1',['siq-pack-v2026.12.29.999','siq-pack-v2026.13.01.1'])
    def test_invalid(self):
        for tag in ['v2026.12.29.1','linux-v2026.12.29.1','siq-pack-v2026.13.01.1','siq-pack-v2025.02.29.1','siq-pack-v2026.12.29.01','siq-pack-v2026.12.29.0','siq-pack-v2026.12.29.1;foo']:
            with self.subTest(tag=tag),self.assertRaises(ValueError):m.metadata(SHA,EPOCH,tag=tag)
        for seq in [None,0,-1,'01','1.2','1000000000']:
            with self.subTest(seq=seq),self.assertRaises(ValueError):m.metadata(SHA,EPOCH,seq)
        with self.assertRaises(ValueError):m.metadata('short',EPOCH,1)
        with self.assertRaises(ValueError):m.metadata(SHA,EPOCH,1,'siq-pack-v2026.12.29.1')
if __name__=='__main__':unittest.main()
