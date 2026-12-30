# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
"""Offline checks for the update controller. Never call Apple or GitHub."""
import json
import os
from pathlib import Path
from unittest import TestCase, main
from unittest.mock import patch
import paired as c

def draft(p='IOS',state='PREPARE_FOR_SUBMISSION',release='MANUAL'):
    return dict(id=p,attributes=dict(appStoreState=state,releaseType=release))

class Delivery(TestCase):
    def setUp(self):
        self.data = dict(version='1.7.0',iosBeta=1100,export='standard-third-party-no-france',
                         notes={p:{'zh-Hans':'更新','en-US':'Update'} for p in c.PLATFORMS})
        self.run = dict(id=20,head_sha='a'*40,conclusion='success',run_attempt=1)
        self.records = {p:(draft(p),'store'+p) for p in c.PLATFORMS}
        self.names = ['selection-'+c.digest(self.data),'signed-'+c.sealed(self.data,self.records,self.run['head_sha'])]
        self.enter(patch.dict(os.environ,FEI_PUBLIC_BETA_GROUP_ID='public',GITHUB_RUN_ID='70'))
        self.enter(patch.object(c.apple,'signed_token',side_effect=AssertionError('No live credentials')))
        self.enter(patch.object(c.subprocess,'check_output',side_effect=AssertionError('No subprocess')))

    def enter(self, context):
        result = context.start()
        self.addCleanup(context.stop)
        return result

    def mock(self,name,value=None):
        return self.enter(patch.object(c,name,return_value=value))

    def test_plan(self):
        with patch.object(Path,'read_text',return_value=json.dumps(self.data)):
            self.assertEqual(c.numbers(c.plan()),{'IOS':('1100','1102'),'MAC_OS':('1101','1103')})
        for override in [dict(version='1.6.0'),dict(iosBeta=1101),dict(iosBeta=9998),dict(notes={}),dict(export='')]:
            with patch.object(Path,'read_text',return_value=json.dumps({**self.data,**override})):
                with self.assertRaises(ValueError): c.plan()

    def test_public_group_and_exact_channels(self):
        self.enter(patch.object(c.apple,'beta_group',return_value=dict(attributes=dict(publicLinkEnabled=True,publicLink='link'))))
        self.mock('rows',[dict(id='1100'),dict(id='1101')])
        def upload(v,n,p):
            return (dict(attributes=dict(state=dict(state='COMPLETE'))),
                    dict(id=n,attributes=dict(version=n,expired=False,processingState='VALID',buildAudienceType='APP_STORE_ELIGIBLE')))
        self.enter(patch.object(c.apple,'exact_upload',side_effect=upload))
        ready = dict(attributes=dict(externalBuildState='IN_BETA_TESTING',autoNotifyEnabled=True))
        detail=self.mock('get',ready)
        self.assertEqual(c.free_ids(self.data),['public','1100','1101'])
        for value in ['READY_FOR_BETA_SUBMISSION','WAITING_FOR_BETA_REVIEW','EXPIRED','IN_BETA_REVIEW']:
            detail.side_effect=[ready,dict(attributes=dict(externalBuildState=value,autoNotifyEnabled=True))]
            self.assertIsNone(c.free_ids(self.data))
        detail.side_effect=None
        self.assertIsNone(c.free_ids({**self.data,'iosBeta':1102}))

    def test_clock_binds_exact_previous_success(self):
        run=dict(id=68,conclusion='success',head_repository={'full_name':c.REPO},event='schedule')
        self.mock('github',{'workflow_runs':[dict(id=70),run]})
        self.mock('artifacts',['clock-plan-100'])
        self.assertEqual(c.previous_clock('plan',150),100)
        self.assertEqual(c.previous_clock('replacement',150),150)
        self.assertEqual(c.previous_clock('plan',95),95)
        run['conclusion']='failure'
        self.assertEqual(c.previous_clock('plan',150),150)

    def setup_clock(self,elapsed):
        self.mock('latest',self.run)
        self.mock('artifacts',self.names)
        self.mock('selected').side_effect=lambda d,p:self.records[p][0]
        self.free=self.mock('free_ids',['public','free1','free2'])
        self.log=self.mock('output')
        self.mock('status')
        self.mock('scope')
        self.mock('metadata')
        self.mock('store_record').side_effect=lambda d,p:self.records[p]
        self.enter(patch.object(c.time,'time',return_value=1000000))
        self.mock('previous_clock',1000000-elapsed)
        self.send=self.mock('submit')

    def test_early(self):
        self.setup_clock(c.DAY-1)
        c.observe(self.data)
        self.log.assert_called_once()
        self.send.assert_not_called()

    def test_due(self):
        self.setup_clock(c.DAY)
        c.observe(self.data)
        self.assertEqual([i.args[1] for i in self.send.call_args_list],list(c.PLATFORMS))

    def test_pause_on_missing_beta(self):
        self.setup_clock(c.DAY)
        self.free.return_value=None
        c.observe(self.data)
        self.log.assert_not_called()
        self.send.assert_not_called()

    def test_missing_signature_approval(self):
        self.setup_clock(c.DAY)
        self.run['conclusion']=None
        c.observe(self.data)
        self.send.assert_not_called()

    def test_wrong_store_archive_or_source(self):
        self.setup_clock(c.DAY)
        self.records['MAC_OS']=(draft('MAC_OS'),'free1')
        with self.assertRaises(ValueError): c.observe(self.data)
        self.send.assert_not_called()

    def test_lost_eligibility_at_submission(self):
        self.setup_clock(c.DAY)
        self.free.side_effect=[['public','free1','free2'],None]
        with self.assertRaises(ValueError): c.observe(self.data)
        self.send.assert_not_called()

    def test_rejection_is_not_retried(self):
        self.setup_clock(c.DAY)
        self.records['MAC_OS'][0]['attributes']['appStoreState']='REJECTED'
        with self.assertRaises(ValueError): c.observe(self.data)
        self.send.assert_not_called()

    def test_no_repeat_after_partial_success(self):
        self.setup_clock(c.DAY)
        self.records['IOS'][0]['attributes']['appStoreState']='WAITING_FOR_REVIEW'
        c.observe(self.data)
        self.assertEqual([i.args[1] for i in self.send.call_args_list],['MAC_OS'])
        self.send.reset_mock()
        self.records['MAC_OS'][0]['attributes']['appStoreState']='IN_REVIEW'
        c.observe(self.data)
        self.send.assert_not_called()

    def test_only_a_single_exact_review_item(self):
        self.mock('rows').side_effect=[[],[dict(relationships={'appStoreVersion':c.apple.link('appStoreVersions','IOS')})]]
        self.mock('store_record',(draft('IOS','READY_FOR_REVIEW','AFTER_APPROVAL'),'storeIOS'))
        self.mock('get',dict(attributes=dict(state='WAITING_FOR_REVIEW')))
        create=self.enter(patch.object(c.apple,'create',return_value=dict(id='submission')))
        write=self.enter(patch.object(c.apple,'patch'))
        c.submit(self.data,'IOS',draft(),'storeIOS')
        self.assertEqual(create.call_count,2)
        self.assertEqual(write.call_args_list[0].args,('appStoreVersions','IOS',{'releaseType':'AFTER_APPROVAL'}))
        write.assert_called_with('reviewSubmissions','submission',{'submitted':True})

    def test_existing_review_not_adopted(self):
        self.mock('rows',[dict(id='foreign')])
        write=self.enter(patch.object(c.apple,'patch'))
        with self.assertRaises(ValueError): c.submit(self.data,'IOS',draft(),'storeIOS')
        write.assert_not_called()

    def test_no_store_upload_can_be_used_as_a_beta(self):
        self.enter(patch.object(c.apple,'accepted_build',return_value={'id':'store','attributes':{}}))
        self.mock('rows',[dict(id='store',relationships=dict(betaGroups={'data':[{'id':'public'}]}))])
        with self.assertRaisesRegex(ValueError,'beta group'): c.store_record(self.data,'IOS',True)

    def test_approval_cannot_be_reused_for_new_selection(self):
        self.setup_clock(c.DAY)
        self.run['head_sha']='b'*40
        with self.assertRaisesRegex(ValueError,'receipt'): c.observe(self.data)
        self.send.assert_not_called()

    def test_same_number_on_another_platform_does_not_match(self):
        self.setup_clock(c.DAY)
        self.records['MAC_OS'][0]['id']='another'
        with self.assertRaisesRegex(ValueError,'receipt'): c.observe(self.data)
        self.send.assert_not_called()

    def test_subscribe_metadata_changes_do_not_get_swept_in(self):
        self.mock('rows').side_effect=[[],[{},{}]]
        self.enter(patch.object(c.apple,'create',return_value=dict(id='submission')))
        write=self.enter(patch.object(c.apple,'patch'))
        with self.assertRaises(ValueError): c.submit(self.data,'IOS',draft(),'storeIOS')
        self.assertEqual(write.call_count,1)

    def test_unexpected_review_attachment_is_blocked(self):
        self.mock('rows').side_effect=[[],[dict(relationships={'appStoreVersion':c.apple.link('appStoreVersions','IOS')})]]
        self.mock('store_record',(draft('IOS','READY_FOR_REVIEW','AFTER_APPROVAL'),'other'))
        self.enter(patch.object(c.apple,'create',return_value=dict(id='submission')))
        write=self.enter(patch.object(c.apple,'patch'))
        with self.assertRaises(ValueError): c.submit(self.data,'IOS',draft(),'storeIOS')
        self.assertEqual(write.call_count,1)

    def test_review_contact_copy_stays_on_same_platform(self):
        attrs=dict(contactFirstName='First',contactLastName='Last',contactPhone='123',contactEmail='a@example.org',
                   notes='Review',demoAccountRequired=False,demoAccountPassword='never copy')
        self.mock('get').side_effect=[dict(attributes=attrs),dict(relationships={'appStoreReviewDetail':{'data':None}})]
        create=self.enter(patch.object(c.apple,'create'))
        c.inherit_review(draft('old'),draft('new'))
        self.assertEqual(create.call_args.args[1]['appStoreVersion']['data']['id'],'new')
        self.assertNotIn('demoAccountPassword',create.call_args.args[2])

    def test_protected_job_is_the_only_store_entry(self):
        root = Path(__file__).resolve().parents[2]
        flow=(root/'.github/workflows/fei-paired.yml').read_text()
        self.assertEqual(flow.count('environment: feinotes-store'),1)
        self.assertIn('needs: [plan, free-mobile, free-mac]',flow)
        self.assertIn('needs: [plan, mac]',flow)
        self.assertIn('needs: [mac, ios]',flow)
        self.assertIn('operation: public-testflight',flow)
        self.assertIn('FEI_TESTFLIGHT_BETA=1',(root/'packaging/ios/run-testflight.sh').read_text())
        for script in ('macos/run-apple-release.sh','ios/run-testflight.sh'):
            self.assertIn('unset FEI_STOREKIT_ANNUAL_PRODUCT FEI_STOREKIT_MONTHLY_PRODUCT',
                          (root/'packaging'/script).read_text())

if __name__=='__main__': main()
