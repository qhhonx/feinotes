# SPDX-License-Identifier: MIT
"""Exercise the store path offline. Never sign, upload or change a real draft."""
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('store', Path(__file__).with_name('store-candidate.py'))
store = importlib.util.module_from_spec(spec)
spec.loader.exec_module(store)
apple = store.apple


class Candidate(unittest.TestCase):
    def setUp(self):
        self.fields = dict(platform='IOS',versionString='1.6.0',releaseType='MANUAL',appStoreState='PREPARE_FOR_SUBMISSION')
        self.upload = dict(id='new', attributes=dict(usesNonExemptEncryption=False))
        self.mocks = {}
        for name in ('rows','request','patch','accepted_build','exact_upload','distribute','distribute_public','submit','publish'):
            m = patch.object(apple,name)
            self.mocks[name] = m.start()
            self.addCleanup(m.stop)
        apple.rows.return_value = [{'attributes': self.fields, 'id': 'mobile'}]
        apple.request.return_value = {'data':None}
        apple.accepted_build.return_value = self.upload
        apple.exact_upload.return_value = (None, None)

    def tearDown(self):
        for name in ('distribute','distribute_public','submit','publish'):
            self.mocks[name].assert_not_called()

    def test_fresh(self):
        store.candidate('1.6.0','1070',False)
        apple.exact_upload.assert_called_once_with('1.6.0','1070','IOS')
        apple.patch.assert_not_called()

    def test_no_reuse(self):
        apple.exact_upload.return_value = ({}, self.upload)
        with self.assertRaises(ValueError): store.candidate('1.6.0','1070',False)
        apple.patch.assert_not_called()

    def test_bad_draft(self):
        for key in self.fields:
            with self.subTest(key=key),patch.dict(self.fields,{key:'wrong'}),self.assertRaises(ValueError):
                store.candidate('1.6.0','1070',True)
        apple.request.return_value = {'data':{'id':'old'}}
        with self.assertRaises(ValueError): store.candidate('1.6.0','1070',True)
        apple.patch.assert_not_called()

    def test_attachment_only(self):
        apple.request.side_effect = [{'data':None},{'data':apple.reference('builds','new')}]
        store.candidate('1.6.0','1070',True)
        apple.accepted_build.assert_called_once_with('store','1.6.0','1070',1200,'IOS')
        apple.patch.assert_called_once_with('appStoreVersions','mobile',relationships={'build':apple.link('builds','new')})

    def test_compliance(self):
        self.upload['attributes'].clear()
        store.candidate('1.6.0','1070',True)
        apple.patch.assert_not_called()
        self.upload['attributes']['usesNonExemptEncryption'] = True
        with self.assertRaises(ValueError): store.candidate('1.6.0','1070',True)
        apple.patch.assert_not_called()


if __name__ == '__main__':
    unittest.main()
