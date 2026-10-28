import copy
import unittest
from backend.export_naming import catalog_title, download_stem


class ExportNamingTests(unittest.TestCase):
    def test_nested_topic_names_export_but_knowledge_section_does_not(self):
        path=[{'id':'c','kind':'course','title':'资料'},
              {'id':'ch','kind':'chapter','title':'章'},
              {'id':'l','kind':'lesson','title':'专题与活动'},
              {'id':'t','kind':'topic','title':'公式的运用'},
              {'id':'s','kind':'section','title':'知识点'}]
        for identity in ('first','renamed'):
            self.assertEqual(catalog_title([{'id':identity,'catalog_path':path}]),'公式的运用')

    def test_common_paper_title_ignores_question_section_and_identity(self):
        path=[{'id':'c','kind':'course','title':'资料'},
              {'id':'ch','kind':'chapter','title':'周末作业'},
              {'id':'l','kind':'lesson','title':'八上第一次月考'},
              {'id':'s','kind':'section','title':'选择题'}]
        q={'id':3,'catalog_path':path}
        other=copy.deepcopy(q);other['id']=999;other['catalog_path'][-1]['id']='other-section'
        self.assertEqual(catalog_title([q]),'八上第一次月考')
        self.assertEqual(catalog_title([q,other]),'八上第一次月考')
        other['catalog_path'][2]['id']='other-paper'
        self.assertEqual(catalog_title([q,other]),'周末作业')

    def test_legacy_missing_catalog_and_multiple_sources(self):
        self.assertEqual(catalog_title([{'lesson':'第8周'},{'lesson':'第8周'}]),'第8周')
        self.assertEqual(catalog_title([{},{}]),'原资料选题')
        self.assertEqual(catalog_title([{'catalog_path':[{'id':'a','kind':'course','title':'甲'}]},
                                        {'catalog_path':[{'id':'b','kind':'course','title':'乙'}]}]),'原资料选题')

    def test_filename_is_portable_without_changing_normal_titles(self):
        self.assertEqual(download_stem('八上第一次月考'),'八上第一次月考')
        self.assertEqual(download_stem('../试卷:甲? '),'.._试卷_甲_')
        self.assertEqual(download_stem('CON'),'_CON')
        self.assertEqual(download_stem(' . '),'原资料选题')
        self.assertEqual(len(download_stem('长'*300)),100)
