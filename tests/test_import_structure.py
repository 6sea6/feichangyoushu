import copy
import unittest
from backend.import_structure import preview_structure


def path(lesson='lesson', title='课时'):
    return [{'id':'group','title':'课时练习','kind':'course'},
            {'id':'chapter','title':'章','kind':'chapter'},
            {'id':lesson,'title':title,'kind':'lesson'},
            {'id':'section','title':'栏目','kind':'section'}]


def question(identity, route=None, source='original'):
    return {'id':identity,'title':'题目','catalog_path':route or path(),
            'catalog_source':{'id':source,'title':'原有练习' if source=='original' else '补充练习'}}


def nodes(value):
    for node in value:
        yield node
        yield from nodes(node['children'])


class ImportStructureTests(unittest.TestCase):
    def test_new_questions_reuse_existing_ancestors_and_preview_does_not_mutate(self):
        old=[question(1),question(2)]
        fresh=question(None,source='supplement')
        changes=[{'key':'new','kind':'new','incoming':fresh}]
        baseline=copy.deepcopy((old,changes))
        result=preview_structure(old,changes)
        root=result['roots'][0]
        self.assertEqual((root['before'],root['after']),(2,3))
        self.assertEqual(result['counts'],{'new':2,'reused':4,'renamed':0,'empty':0})
        lesson=next(n for n in nodes(result['roots']) if n['kind']=='lesson')
        self.assertEqual(lesson['sources'],[{'title':'原有练习','before':2,'after':2},
                                           {'title':'补充练习','before':0,'after':1}])
        self.assertEqual([(n['kind'],n['title'],n['before'],n['after']) for n in lesson['children']],
                         [('source','原有练习',2,2),('source','补充练习',0,1)])
        self.assertEqual(lesson['children'][1]['children'][0]['title'],'栏目')
        self.assertEqual((old,changes),baseline)

    def test_moves_show_previous_branch_and_project_metadata_even_for_conflict(self):
        old=[question(1)]
        fresh=question(None,path('moved','新课时'))
        result=preview_structure(old,[{'id':1,'key':'q','kind':'conflict','incoming':fresh}])
        self.assertEqual((result['before_questions'],result['after_questions']),(1,1))
        lessons=[n for n in nodes(result['roots']) if n['kind']=='lesson']
        self.assertEqual({n['title']:(n['before'],n['after'],n['status']) for n in lessons},
                         {'课时':(1,0,'empty'),'新课时':(0,1,'new')})
        self.assertEqual(result['moves'][0]['questions'],1)

    def test_repeated_import_is_unchanged_and_rename_is_distinct_from_new_node(self):
        old=[question(1)]
        result=preview_structure(old,[{'id':1,'key':'q','kind':'unchanged','incoming':question(None)}])
        self.assertTrue(all(n['status']=='unchanged' for n in nodes(result['roots'])))
        self.assertEqual(result['moves'],[])
        renamed=path(title='课时新名称')
        result=preview_structure(old,[{'id':1,'key':'q','kind':'updated','incoming':question(None,renamed)}])
        self.assertEqual(result['counts']['renamed'],1)
        lesson=next(n for n in nodes(result['roots']) if n['kind']=='lesson')
        self.assertEqual((lesson['before_title'],lesson['title']),('课时','课时新名称'))

    def test_same_name_with_different_identity_is_not_merged(self):
        old=[question(1)]
        for identity in ('another','renamed-id'):
            fresh=question(None,path(identity))
            result=preview_structure(old,[{'key':'new','kind':'new','incoming':fresh}])
            lessons=[n for n in nodes(result['roots']) if n['kind']=='lesson']
            self.assertEqual(len(lessons),1)
            self.assertEqual((lessons[0]['before'],lessons[0]['after']),(0,1))
            self.assertEqual((result['roots'][0]['before'],result['roots'][0]['after']),(1,2))
            self.assertEqual({n['status'] for n in lessons},{'new'})  # Only affected branch is shown.

    def test_unmentioned_question_stays_in_previous_branch_when_one_moves(self):
        old=[question(1),question(2)]
        result=preview_structure(old,[{'id':1,'key':'q','kind':'updated','incoming':question(None,path('moved','新课时'))}])
        self.assertEqual((result['before_questions'],result['after_questions']),(2,2))
        prior=next(n for n in nodes(result['roots']) if n['kind']=='lesson' and n['title']=='课时')
        self.assertEqual((prior['before'],prior['after'],prior['status']),(2,1,'updated'))

    def test_source_transfer_is_visible_even_when_semantic_path_stays_same(self):
        old=[question(1),question(2)]
        result=preview_structure(old,[{'id':1,'key':'q','kind':'updated','incoming':question(None,source='supplement')}])
        lesson=next(n for n in nodes(result['roots']) if n['kind']=='lesson')
        self.assertEqual({n['title']:(n['before'],n['after']) for n in lesson['children']},{'原有练习':(2,1),'补充练习':(0,1)})
        self.assertEqual((result['before_questions'],result['after_questions']),(2,2))

