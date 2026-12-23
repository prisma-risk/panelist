# SPDX-License-Identifier: Apache-2.0
"""Publication refusal and recovery without any external writes."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import struct
import unittest
from unittest.mock import call, patch
import urllib.error

SPEC = importlib.util.spec_from_file_location("release_publish", Path(__file__).with_name("release_publish.py"))
RELEASE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(RELEASE)


class PublicationTests(unittest.TestCase):
    def test_registry_requires_same_unyanked_checksum_and_actual_archive(self):
        content = b"archive"
        digest = hashlib.sha256(content).hexdigest()
        row = {"name": "panelist", "vers": "0.4.0", "yanked": False, "cksum": digest}
        with patch.object(RELEASE, "request", side_effect=[json.dumps(row).encode(), content]) as request:
            self.assertTrue(RELEASE.registry_state("0.4.0", digest))
        self.assertEqual(request.call_count, 2)
        for changes in ({"yanked": True}, {"cksum": "a" * 64}, {"name": "other"}):
            with patch.object(RELEASE, "request", return_value=json.dumps(row | changes).encode()) as request:
                with self.assertRaises(ValueError):
                    RELEASE.registry_state("0.4.0", digest)
                self.assertEqual(request.call_count, 1)
        with patch.object(RELEASE, "request", side_effect=[json.dumps(row).encode(), b"changed"]):
            with self.assertRaises(ValueError):
                RELEASE.registry_state("0.4.0", digest)

    def test_existing_identical_version_has_no_upload(self):
        with patch.object(RELEASE, "registry_state", return_value=True), patch.object(RELEASE, "request") as request:
            RELEASE.publish_crate("0.4.0", "digest", {}, b"archive")
        request.assert_not_called()

    def test_upload_uses_cargo_framing_and_does_not_repeat_uncertain_write(self):
        metadata = {"name": "panelist", "vers": "0.4.0"}
        with patch.dict(os.environ, {"CARGO_REGISTRY_TOKEN": "synthetic"}), patch.object(RELEASE, "registry_state", side_effect=[False, False, True]), patch.object(RELEASE.time, "sleep"), patch.object(RELEASE, "request", side_effect=ValueError("uncertain")) as request:
            RELEASE.publish_crate("0.4.0", "digest", metadata, b"archive")
        request.assert_called_once()
        call = request.call_args
        self.assertEqual(call.args, ("https://crates.io/api/v1/crates/new",))
        self.assertEqual(call.kwargs["method"], "PUT")
        frame = call.kwargs["payload"]
        size, = struct.unpack("<I", frame[:4])
        self.assertEqual(json.loads(frame[4:4 + size]), metadata)
        length, = struct.unpack("<I", frame[4 + size:8 + size])
        self.assertEqual(frame[8 + size:], b"archive")
        self.assertEqual(length, 7)

    def test_unobserved_upload_never_succeeds_or_retries_put(self):
        with patch.dict(os.environ, {"CARGO_REGISTRY_TOKEN": "synthetic"}), patch.object(RELEASE, "registry_state", return_value=False), patch.object(RELEASE.time, "sleep"), patch.object(RELEASE, "request", return_value=b"{}") as request:
            with self.assertRaises(ValueError):
                RELEASE.publish_crate("0.4.0", "digest", {}, b"archive")
        request.assert_called_once()

    def test_tag_conflicts_refuse_before_signing_or_pushing(self):
        for reference, target in [({"object": {"type": "commit"}}, "a" * 40), ({"object": {"type": "tag"}}, "b" * 40)]:
            with patch.object(RELEASE, "request", return_value=reference), patch.object(RELEASE, "git", side_effect=["", target]) as git, patch.object(RELEASE.subprocess, "run") as verify:
                with self.assertRaises(ValueError):
                    RELEASE.signed_tag("example/panelist", "0.4.0", "a" * 40, "synthetic")
            verify.assert_not_called()
            self.assertFalse(any(call.args[0] == "push" for call in git.call_args_list))

    def test_new_tag_preserves_offline_rekor_bundle_mode_without_force(self):
        with patch.object(RELEASE, "request", return_value=None) as request, patch.object(RELEASE, "git", side_effect=["", "", "a" * 40]) as git, patch.object(RELEASE.subprocess, "run"):
            self.assertEqual(RELEASE.signed_tag("example/panelist", "0.4.0", "a" * 40, "synthetic"), ("v0.4.0", False))
        self.assertEqual(request.call_args.kwargs["token"], "synthetic")
        signing = git.call_args_list[1].args
        self.assertIn("gitsign.rekorMode=offline", signing)
        self.assertIn("-s", signing)
        self.assertNotIn("--force", signing)

    def test_signature_verifies_workflow_identity_issuer_and_dispatch_trigger(self):
        with patch.object(RELEASE, "request", return_value={"object": {"type": "tag"}}), patch.object(RELEASE, "git", side_effect=["", "a" * 40]), patch.object(RELEASE.subprocess, "run") as verify:
            self.assertEqual(RELEASE.signed_tag("example/panelist", "0.4.0", "a" * 40, "synthetic"), ("v0.4.0", True))
        command = verify.call_args.args[0]
        self.assertIn("https://github.com/example/panelist/.github/workflows/release-plz.yml@refs/heads/main", command)
        self.assertIn("https://token.actions.githubusercontent.com", command)
        self.assertIn("workflow_dispatch", command)

    def test_conflicting_github_receipt_has_no_write_effect(self):
        release = {"id": 1, "name": "v0.4.0", "tag_name": "v0.4.0", "prerelease": False, "draft": False,
                   "body": "Public notes", "assets": [{"name": "cargo-package-manifest.json", "digest": "sha256:wrong"}]}
        with patch.dict(os.environ, {"RELEASE_NOTES": "Public notes"}), patch.object(RELEASE, "request", return_value=release) as request:
            with self.assertRaises(ValueError):
                RELEASE.publish_github("example/panelist", "v0.4.0", "a" * 40, "b" * 40, "0.4.0", [], "synthetic")
        request.assert_called_once()
        self.assertNotIn("method", request.call_args.kwargs)

    def test_verified_github_receipt_reconciles_without_upload_or_edit(self):
        receipt = {"schema_version": 1, "repository": "example/panelist", "package": "panelist", "version": "0.4.0",
                   "source_sha": "a" * 40, "release_sha": "b" * 40, "index_url": "https://index.crates.io/", "distributions": []}
        digest = "sha256:" + hashlib.sha256(json.dumps(receipt, sort_keys=True).encode()).hexdigest()
        release = {"id": 1, "name": "v0.4.0", "tag_name": "v0.4.0", "prerelease": False, "draft": False,
                   "body": "Public notes", "assets": [{"name": "cargo-package-manifest.json", "state": "uploaded", "digest": digest}]}
        with patch.dict(os.environ, {"RELEASE_NOTES": "Public notes"}), patch.object(RELEASE, "request", return_value=release) as request:
            RELEASE.publish_github("example/panelist", "v0.4.0", "a" * 40, "b" * 40, "0.4.0", [], "synthetic")
        self.assertEqual(request.call_count, 2)
        self.assertTrue(all("method" not in call.kwargs for call in request.call_args_list))

    def test_redirects_refuse_credential_forwarding(self):
        with self.assertRaises(ValueError):
            RELEASE.NoRedirect().redirect_request(None, None, 302, "redirect", {}, "https://example.test")


class GitHubReleaseTests(unittest.TestCase):
    """Drive the production HTTP client with scripted GitHub responses."""

    repository = "example/panelist"
    source = "a" * 40
    commit = "b" * 40
    version = "0.6.0"
    tag = "v0.6.0"
    base = f"https://api.github.com/repos/{repository}"
    ref = f"{base}/git/ref/tags/{tag}"
    releases = f"{base}/releases"
    by_tag = f"{releases}/tags/{tag}"
    listing = f"{releases}?per_page=100&page="
    by_id = f"{releases}/42"
    upload = f"https://uploads.github.com/repos/{repository}/releases/42/assets?name=cargo-package-manifest.json"

    def setUp(self):
        self.enterContext(patch.dict(os.environ, {"RELEASE_NOTES": "Public notes"}))
        self.output = self.enterContext(patch("sys.stdout", new_callable=io.StringIO))
        self.sleep = self.enterContext(patch.object(RELEASE.time, "sleep"))
        self.open = self.enterContext(patch.object(RELEASE.urllib.request, "build_opener")).return_value.open
        self.distributions = [
            {"package": name, "filename": f"{name}-0.6.0.crate", "sha256": digest * 64}
            for name, digest in [("panelist-macros", "c"), ("panelist", "d")]
        ]
        self.receipt = json.dumps({
            "schema_version": 1, "repository": self.repository, "package": "panelist",
            "source_sha": self.source, "release_sha": self.commit, "version": self.version,
            "index_url": "https://index.crates.io/",
            "distributions": [{"filename": d["filename"], "sha256": d["sha256"]}
                              for d in reversed(self.distributions)],
        }, sort_keys=True).encode()
        self.asset = {"name": "cargo-package-manifest.json", "state": "uploaded",
                      "digest": "sha256:" + hashlib.sha256(self.receipt).hexdigest()}
        self.draft = {"id": 42, "name": self.tag, "tag_name": self.tag, "body": "Public notes",
                      "draft": True, "prerelease": False, "assets": []}
        self.ready = self.draft | {"assets": [self.asset]}
        self.public = self.ready | {"draft": False}

    def respond(self, *responses):
        def response(value):
            if isinstance(value, int):
                return urllib.error.HTTPError("private-url", value, "private-message", {}, None)
            if isinstance(value, Exception):
                return value
            return io.BytesIO(json.dumps(value).encode())
        self.open.side_effect = [response(value) for value in responses]

    def requests(self):
        return [c.args[0] for c in self.open.call_args_list]

    def writes(self):
        return [(r.method, r.full_url) for r in self.requests() if r.method != "GET"]

    def publish(self):
        RELEASE.publish_github(self.repository, self.tag, self.source, self.commit,
                               self.version, self.distributions, "synthetic")

    def test_signed_tag_can_take_time_to_appear(self):
        self.respond(404, 503, {"object": {"type": "tag", "sha": self.commit}})
        with patch.object(RELEASE, "git", return_value=self.commit):
            RELEASE.verify_remote_tag(self.repository, self.tag, "synthetic")
        self.assertEqual(self.sleep.call_args_list, [call(1), call(2)])
        self.assertEqual([r.full_url for r in self.requests()], [self.ref] * 3)
        self.assertTrue(all(r.get_header("Authorization") == "Bearer synthetic" for r in self.requests()))
        self.assertFalse(self.writes())

    def test_remote_tag_conflicts_and_auth_errors_fail_immediately(self):
        for response in ({"object": {"type": "tag", "sha": self.source}},
                         {"object": {"type": "commit", "sha": self.commit}}, 403):
            with self.subTest(response=response), patch.object(RELEASE, "git", return_value=self.commit):
                self.respond(response)
                with self.assertRaises(RELEASE.PublicationError):
                    RELEASE.verify_remote_tag(self.repository, self.tag, "synthetic")
        self.sleep.assert_not_called()
        self.assertFalse(self.writes())

    def test_create_upload_publish_and_verify_with_delayed_visibility(self):
        self.respond(404, [], self.draft, 404, self.draft, self.asset, self.draft,
                     self.ready, self.public, 404, self.public)
        self.publish()
        self.assertEqual([(r.method, r.full_url) for r in self.requests()], [
            ("GET", self.by_tag), ("GET", self.listing + "1"), ("POST", self.releases),
            ("GET", self.by_id), ("GET", self.by_id), ("POST", self.upload),
            ("GET", self.by_id), ("GET", self.by_id), ("PATCH", self.by_id),
            ("GET", self.by_tag), ("GET", self.by_tag),
        ])
        self.assertTrue(all(r.get_header("Authorization") == "Bearer synthetic" for r in self.requests()))
        self.assertTrue(json.loads(self.requests()[2].data)["draft"])
        upload = self.requests()[5]
        self.assertEqual(upload.get_header("Accept"), "application/vnd.github+json")
        self.assertEqual(upload.get_header("Content-type"), "application/json")
        self.assertEqual(upload.get_header("Content-length"), str(len(self.receipt)))
        self.assertEqual(upload.data, self.receipt)
        self.assertEqual(json.loads(self.requests()[8].data), {"draft": False})

    def test_resume_existing_draft_on_second_page_without_creating_another(self):
        self.respond(404, [{"tag_name": "other"}] * 100, [self.draft], self.draft,
                     self.asset, self.ready, self.public, self.public)
        self.publish()
        self.assertEqual(self.requests()[2].full_url, self.listing + "2")
        self.assertEqual(self.writes(), [("POST", self.upload), ("PATCH", self.by_id)])

    def test_resume_after_upload_checks_asset_by_id_before_publishing(self):
        pending = self.draft | {"assets": [self.asset | {"digest": None}]}
        self.respond(404, [pending], pending, self.ready, self.public, self.public)
        self.publish()
        self.assertEqual(self.writes(), [("PATCH", self.by_id)])
        self.assertEqual(self.requests()[2].full_url, self.by_id)

    def test_receipt_added_after_listing_is_never_uploaded_twice(self):
        self.respond(404, [self.draft], self.ready, self.ready, self.public, self.public)
        self.publish()
        self.assertEqual(self.writes(), [("PATCH", self.by_id)])

    def test_changed_draft_identity_refuses_upload(self):
        self.respond(404, [self.draft], self.draft | {"id": 43})
        with self.assertRaisesRegex(RELEASE.PublicationError, "Conflicting GitHub release"):
            self.publish()
        self.assertFalse(self.writes())

    def test_unconfirmed_creation_does_not_create_a_second_draft(self):
        self.respond(404, [], 422, *([404, []] * 6))
        with self.assertRaisesRegex(RELEASE.PublicationError, "did not become visible"):
            self.publish()
        self.assertEqual(self.writes(), [("POST", self.releases)])

    def test_lost_responses_are_reconciled_without_repeating_writes(self):
        self.respond(404, [], TimeoutError(), 404, [self.draft], self.draft, 502,
                     self.ready, ConnectionResetError(), self.public)
        self.publish()
        self.assertEqual(self.writes(), [("POST", self.releases), ("POST", self.upload),
                                         ("PATCH", self.by_id)])

    def test_ambiguous_or_mismatched_drafts_are_never_modified(self):
        for candidates in ([self.draft, self.ready], [self.draft | {"name": "Other"}],
                           [self.draft | {"body": "Other"}], [self.draft | {"prerelease": True}],
                           [self.draft | {"assets": [{"name": "unrelated"}]}],
                           [self.draft | {"assets": [self.asset, self.asset]}],
                           [self.draft | {"assets": [self.asset | {"digest": "sha256:wrong"}]}]):
            with self.subTest(candidates=candidates):
                self.respond(404, candidates)
                with self.assertRaises(RELEASE.PublicationError):
                    self.publish()
                self.assertFalse(self.writes())
        self.sleep.assert_not_called()

    def test_upload_must_be_verified_before_publish(self):
        self.respond(404, [self.draft], self.draft, self.asset, *([self.draft] * 6))
        with self.assertRaisesRegex(RELEASE.PublicationError, "did not become visible"):
            self.publish()
        self.assertEqual(self.writes(), [("POST", self.upload)])
        self.assertEqual(self.sleep.call_count, 5)

    def test_wrong_digest_on_upload_prevents_publication(self):
        self.respond(404, [self.draft], self.draft, self.asset | {"digest": "sha256:wrong"})
        with self.assertRaisesRegex(RELEASE.PublicationError, "receipt mismatch"):
            self.publish()
        self.assertEqual(self.writes(), [("POST", self.upload)])

    def test_final_read_verifies_release_id_notes_and_digest(self):
        for change in ({"id": 55}, {"body": "Changed"}, {"tag_name": "v0.7.0"},
                       {"assets": [self.asset | {"digest": "sha256:wrong"}]}):
            with self.subTest(change=change):
                self.respond(self.public, self.public | change)
                with self.assertRaises(RELEASE.PublicationError):
                    self.publish()
        self.assertFalse(self.writes())

    def test_rejected_upload_reports_only_stage_and_status(self):
        self.respond(404, [self.draft], self.draft, 415)
        with self.assertRaisesRegex(RELEASE.RequestError, "HTTP 415") as error:
            self.publish()
        message = self.output.getvalue() + str(error.exception)
        self.assertIn("Uploading GitHub publication receipt", message)
        for private in ("private-url", "private-message", "synthetic", "Public notes"):
            self.assertNotIn(private, message)
        self.assertEqual(self.writes(), [("POST", self.upload)])


if __name__ == "__main__":
    unittest.main()
