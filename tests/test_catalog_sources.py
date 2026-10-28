import copy,unittest
from backend.catalog_structure import catalog_tree,navigation_path

class CatalogSourceTests(unittest.TestCase):
    def fixture(self,prefix=''):
        path=[dict(kind=k,id=prefix+k,title=t) for k,t in [('course','课程'),('chapter','章'),('lesson','课时'),('topic','专题'),('section','同名栏目')]]
        return [dict(id=i,title=str(i),catalog_path=copy.deepcopy(path),catalog_source=dict(id=prefix+source,title=title))
                for i,source,title in [(1,'a','资料甲'),(2,'a','资料甲'),(3,'b','资料乙')]]

    def test_source_is_below_lesson_and_identical_paths_stay_separate(self):
        questions=self.fixture();before=copy.deepcopy(questions)
        tree=catalog_tree(questions,lambda q:[dict(id='pdf'+q['catalog_source']['id'])])
        lesson=tree['sources'][0]['children'][0]['children'][0]
        self.assertEqual(lesson['question_ids'],[1,2,3])
        a,b=lesson['children'];self.assertEqual([a['kind'],b['kind']],['source','source'])
        self.assertEqual([a['question_ids'],b['question_ids']],[[1,2],[3]])
        self.assertNotEqual(a['children'][0]['children'][0]['id'],b['children'][0]['children'][0]['id'])
        self.assertEqual(a['originals'],[dict(id='pdfa')]);self.assertEqual(b['originals'],[dict(id='pdfb')])
        self.assertEqual(questions,before)
        self.assertEqual(navigation_path(questions[0]),before[0]['catalog_path'])
        self.assertEqual(tree['uncatalogued_count'],0)

    def test_single_source_and_changed_identity_keep_the_same_hierarchy(self):
        for prefix in ['', 'renamed-']:
            tree=catalog_tree(self.fixture(prefix)[:2])
            lesson=tree['sources'][0]['children'][0]['children'][0]
            self.assertEqual([(n['kind'],n['title'],n['question_ids']) for n in lesson['children']], [('source','资料甲',[1,2])])
