import copy,unittest
from backend.catalog_structure import validate_catalog,package_navigation

class SectionSourcesTests(unittest.TestCase):
    def fixture(self):
        path=[dict(kind=k,id=k,title=k) for k in ('course','chapter','lesson','section')]
        return dict(source=dict(id='original',title='原有练习'),paths={'one':path,'two':copy.deepcopy(path)})

    def test_optional_override_preserves_default_and_input(self):
        catalog=self.fixture();catalog['section_sources']={'two':dict(id='supplement',title='补充练习')};before=copy.deepcopy(catalog)
        validate_catalog(catalog,{'one','two'})
        for key,title in [('one','原有练习'),('two','补充练习')]:
            route,source=package_navigation(dict(id='c',title='课程',catalog=catalog),dict(id='ch',title='章'),dict(id='le',title='课时'),dict(id=key,title='栏目'))
            self.assertEqual(source['title'],title);self.assertEqual(route,catalog['paths'][key])
        self.assertEqual(catalog,before)

    def test_old_catalog_and_invalid_overrides(self):
        catalog=self.fixture();validate_catalog(catalog,{'one','two'})
        for overrides in [[],{'missing':dict(id='x',title='x')},{'one':dict(id='../bad',title='x')},{'one':dict(id='original',title='不同名称')},{'one':dict(id='x',title='')}]:
            invalid=copy.deepcopy(catalog);invalid['section_sources']=overrides
            with self.assertRaises(ValueError):validate_catalog(invalid,{'one','two'})
