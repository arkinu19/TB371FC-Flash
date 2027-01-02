TB371FC Flash v2.1.4 / Windows x64

## v2.1.4 · 9008 첫 응답 시간 초과 시 초기화 재시도 복구

Sahara 첫 응답 대기(SAHARA_WAIT_HELLO)에서 태블릿이 아무 응답도 보내지 않아 30초 제한으로 중단될 때 9008 상태 초기화(-k) 재시도가 건너뛰어지던 문제를 수정했습니다. 첫 대기 중 1바이트도 수신하지 못하고 종료가 확인된 경우에 한해 연결 대상을 다시 확인하고 9008 초기화를 한 번 시도합니다. 데이터를 일부라도 수신했거나 초기화 중 시간이 초과된 경우에는 기존처럼 재시도하지 않고 즉시 중단합니다.

## v2.1.3 · 프록시 환경의 패키지 목록

기본 목록 서버(raw.githubusercontent.com)에 연결하지 못하면 GitHub API에서 같은 파일을 한 번 더 요청합니다. 인증서와 패키지 검증은 그대로 유지합니다. 두 경로 모두 실패해도 앱을 닫기 전까지 기존 목록을 유지합니다. 처음 목록을 불러오지 못하면 화면의 안내와 활동 기록에서 오류를 확인해 주세요. 대체 경로를 사용하면 5분 뒤에 자동으로 다시 조회합니다. 수동 새로고침은 바로 사용할 수 있습니다.

## v2.1.2 · R5 단독 리락

단독 리락에서 Fastboot 제품명과 이전 ADB 연결 기록을 확인하던 조건을 제거했습니다. **TB371FC 한 대만 연결하고 작업 중에는 다른 기기를 연결하지 마세요.** fastbootd에서 부트로더로 전환하면 다시 감지된 Fastboot 기기를 사용합니다.

R5 PS1처럼 `unlocked=no`이면 재부팅만 요청합니다. 그 외에는 `partition-size:proinfo` 응답 값이 비어 있으면 중단하고, 값이 있으면 잠금 명령을 한 번 보냅니다. 이 기능은 GPT를 변경하거나 `proinfo`를 만들지 않습니다. 리락을 확정하면 데이터가 지워지므로 백업하고, 잠금 부팅이 검증된 ROM에서만 진행하세요.

## v2.1.1 · 부트로더 리락

R5 플래셔의 리락 절차를 반영했습니다. fastbootd에서는 부트로더 Fastboot로 자동 전환합니다. 이미 잠겨 있으면 재부팅만 요청합니다. 잠금이 풀려 있으면 `proinfo`를 확인하고 잠금 명령을 한 번 보냅니다.

**태블릿에서 확정하면 데이터가 지워집니다.** 백업을 마치고 잠금 부팅이 검증된 ROM에서만 진행하세요. 볼륨 버튼으로 `LOCK THE BOOTLOADER`를 선택한 뒤 전원 버튼으로 확정합니다. 응답이 끊기면 다시 시도하기 전에 태블릿 화면과 잠금 상태를 확인하세요. 전체 설치와 리락은 계속 별도 작업입니다.

## v2.1.0 · 9008 연결과 로더 전송

Sahara 연결 중 Firehose XML 응답이 오면 전송을 중단합니다. 전원 버튼을 길게 눌러 9008 모드에서 나온 뒤 다시 진입하세요. 응답이 0바이트로 확인된 경우에만 연결 대상을 다시 확인하고 9008 초기화를 한 번 시도합니다.

첫 응답 대기는 30초, 초기화 후 응답 대기는 20초, 로더 전송은 시도당 최대 120초입니다. 이 제한은 파티션 기록에 적용되지 않습니다.

## v2.0.8 · R14.1 커널 복구

V3 적용 후 부팅이 멈췄다면 **커널 바꾸기 → NonRoot V9 #101 또는 KernelSU-Next V9 #102**를 선택하세요. 9008 모드에서 Android 부팅 없이 복구할 수 있습니다. 이미 R14.1을 설치한 A 슬롯 기기에서만 사용하세요. Flash가 서명된 GitHub 목록과 태블릿의 기반을 대조합니다. 9008에서는 OTA 버전을 읽을 수 없어 설치 이력은 직접 확인해야 합니다. PC 검증을 마쳤으며 실제 복구는 아직 시험하지 않았습니다.

## v2.0.7 전체 설치 뒤 저장 공간, 경고 추가

전체 설치를 한 뒤 저장 공간이 실제보다 작게(예: 64GB) 잡힐 수 있던 문제를 고쳤습니다. 첫 부팅 때 데이터 영역을 기기의 전체 용량으로 새로 만들게 합니다. 데이터를 유지하는 설치는 그대로입니다. PC에서만 시험했고 실제 태블릿에서는 아직 확인하지 않았습니다. 그래도 작게 잡히면 리커버리에서 공장 초기화를 하세요.
전체 백업 화면에 기기 잠금을 해제하고 백업하라는 경고와 따로 백업하라는 권장을 넣었습니다.
전체 설치 전에 기기가 벽돌이 될 수 있다는 면책 사항에 동의해야 시작할 수 있습니다.

Fixed storage that could show up smaller than it is (64GB, for example) after a full installation. The data area is now created again at the tablet's full size on the first start. Installations that keep your data are unchanged. This was tested on a PC only, not yet on a real tablet. If the size is still too small, do a factory reset in recovery.
The full backup screens now warn you to remove the device lock before backing up, and recommend a separate backup.
Before a full installation you must agree to a disclaimer that the tablet can be bricked.

## v2.0.6 작업 로그 화면에 9008 원문 표시

9008 전송 도구(QSaharaServer, fh_loader)가 출력한 원문이 앱의 작업 로그에도 모두 나오고, 로그를 복사할 때 함께 들어갑니다. 2.0.5에서는 진단 로그 파일에만 남았습니다.
QSaharaServer가 연결 단계를 더 자세히 출력합니다.
태블릿이 아무 응답도 하지 않으면 9008 상태를 초기화하고 한 번 더 시도합니다. 초기화를 지원하지 않는 기기도 있습니다.

The whole output of the 9008 transfer tools (QSaharaServer and fh_loader) now also appears in the app's activity log and is included when you copy the log. In 2.0.5 it was only kept in the diagnostic log file.
QSaharaServer now prints each step of the connection in more detail.
If the tablet does not answer at all, its 9008 state is reset and the connection is tried once more. Some devices do not support the reset.

## v2.0.5 9008 원문 기록

9008 전송 도구(QSaharaServer, fh_loader)가 출력한 원문이 모두 진단 로그에 남습니다. 성공, 실패, 취소, 도구가 시작하지 못한 경우를 모두 기록합니다.
폴더 경로, 일련번호, 사용자와 PC 이름은 가립니다. 오류 코드, 포트, 파일 이름은 그대로 남습니다.

The whole output of the 9008 transfer tools (QSaharaServer and fh_loader) is now kept in the diagnostic log, whether the transfer succeeds, fails, is cancelled or the tool cannot start.
Folder paths, serial numbers, and user and PC names are hidden. Error codes, ports and file names stay readable.

## v2.0.4 오류 기록과 업데이트 개선

전송 도구가 실패하면 도구가 낸 오류 내용이 진단 로그에 남습니다. 경로, 일련번호, 사용자 이름은 가립니다.
다른 Flash 창이 열려 있어도 업데이트를 적용합니다. 첫 화면에 있던 창은 새 버전으로 다시 열립니다.
다른 창에서 설치나 백업 같은 작업이 진행 중일 때만 끝날 때까지 기다리라고 안내합니다.

If a transfer tool fails, its error message is now kept in the diagnostic log. Paths, serial numbers and user names are hidden.
Updates are applied even if other Flash windows are open. A window on the first screen opens again with the new version.
You are asked to wait only while another window is busy with a job such as an installation or a backup.

## v2.0.3 9008 드라이버 확인

설치 정보(INF)만 남고 드라이버 파일이 없으면 "설치됨"이 아니라 설치가 필요하다고 표시합니다.
"9008 드라이버 설치됨"을 누르면 설정이 열리고, 설치된 상태에서도 다시 설치할 수 있습니다.
드라이버를 설치하거나 제거하면 표시가 바로 바뀝니다.

If only the setup information (INF) is left and the driver file is missing, the app now says that the driver has to be installed.
Selecting "9008 driver installed" opens Settings, where the driver can be installed again at any time.
The status changes right after the driver is added or removed.

## v2.0.2 언락한 태블릿의 커널 설치

부트로더를 언락한 태블릿에도 커널을 설치할 수 있습니다. 시스템 검증(AVB)이 켜져 있어야 합니다. 언락된 실제 태블릿에서는 아직 확인하지 않았으니 먼저 백업하세요.
시스템 검증을 끈 태블릿에는 설치하지 않습니다. 커널을 설치하면 검증이 다시 켜져 부팅되지 않을 수 있습니다.
커널 설치 조건이 맞지 않으면 멈춘 이유를 화면에 표시하고, 잠금과 검증 상태를 진단 로그에 남깁니다.

Kernels can now be installed on a tablet with an unlocked bootloader, as long as system verification (AVB) is on. This has not been confirmed on a real unlocked tablet yet, so back up first.
The app does not install a kernel when system verification is off. The new kernel would turn verification on again, and the tablet might not start.
If a requirement is not met, the app shows the reason and saves the lock and verification state in the diagnostic log.

## v2.0.1 강제 업데이트 목록

강제 업데이트 목록을 GitHub에서 받아옵니다. 새 강제 업데이트가 올라오면 Flash를 업데이트하지 않아도 목록에 표시됩니다.
쓰기 전에 패키지의 이미지 해시, 파티션 구성과 커널·부팅 이미지가 서로 맞는지 확인하고, 맞지 않으면 태블릿에 쓰지 않고 멈춥니다. 쓰는 위치와 크기는 앱에 고정되어 있습니다.
인터넷에 연결하지 않았을 때는 PC에 받아 둔 R12 078과 R12.2 패키지만 목록에 표시됩니다.

Forced updates now come from the GitHub list, so a new one shows up without updating Flash.
Before writing, the app checks the image hashes, the partition layout and that the kernel and boot images belong together. If anything does not fit, it stops before the tablet is written. The places and sizes to write are fixed in the app.
Without an internet connection, only the R12 078 and R12.2 packages already on your PC are listed.

## v2.0 새 화면과 기기 전체 백업

첫 화면에서 할 일을 고르면 파일 받기, 태블릿 연결, 확인, 설치를 차례로 안내합니다. 9008 연결 방법은 그림으로 보여 줍니다.
기기 전체 백업 · 복원을 추가했습니다. 시스템, 앱, 설정과 계정을 포함한 저장 공간 전체를 섹터 단위 이미지로 PC에 저장합니다. 빈 공간은 빼고 저장하므로 PC에는 사용자 데이터에 약 10~20 GiB를 더한 공간이 필요하고, 시작할 때 최소 24 GiB가 비어 있어야 합니다. 지운 데이터가 남아 있으면 더 커질 수 있습니다. exFAT나 FAT32 드라이브와 폴더를 다른 곳에 복사할 때는 전체 크기(128GB 모델 약 119 GiB)를 차지할 수 있습니다.
One UI 백업 → One UI 재설치 → One UI 복원은 실제 태블릿에서 확인했습니다. 복원한 뒤 삼성 계정이나 구글 계정은 다시 로그인해야 할 수 있습니다. 기기가 잠긴 상태로 백업 후 복구 시 기기 잠금이 풀리지 않을 수 있으니 기기 잠금을 해제하고 백업하세요. ZUI -> OneUI9 -> ZUI 복귀 후 복원이 됐으나 잠금이 풀리지 않는다는 보고가 있었습니다. 현재 툴의 백업을 신뢰하지 마시고 따로 백업하시는 걸 권장드립니다. 백업한 바로 그 태블릿에만 되돌릴 수 있습니다. 백업 뒤에 공장 초기화, 시스템 업데이트 또는 부트로더 잠금 변경을 했다면 데이터가 열리지 않아 초기화해야 할 수 있습니다.
백업 폴더에는 개인 정보가 그대로 들어 있으니 안전한 곳에 보관하세요. 복원은 기기 고유 정보, 보안 키, 잠금 상태, 부팅 펌웨어와 파티션 표에 쓰지 않습니다.
복원 전에 태블릿 안의 일련번호가 백업과 같은지 확인하고, 다르거나 읽을 수 없으면 멈춥니다. 설치 패키지가 persist 같은 보안 키나 고유 정보 영역에 쓰려고 하면 태블릿에 쓰기 전에 멈춥니다.
상단의 9008 드라이버 버튼으로 설치 여부를 확인하고 바로 설치할 수 있습니다. 연결된 태블릿의 USB 속도도 표시합니다.
GitHub와 PC 어디에도 파일이 없는 패키지는 목록에 표시하지 않습니다. Kernel Maker는 2.0부터 Windows ZIP에 들어 있지 않습니다.
아래 이전 버전 안내의 메뉴 이름은 2.0 화면과 다를 수 있습니다.

Choose a task on the first screen. The app then walks you through the download, the connection, the final checks and the installation. Pictures show how to connect in 9008 mode.
Full device backup and restore saves the entire storage to your PC as a sector-by-sector image, including the system, apps, settings and accounts. Empty space is left out, so the PC needs about the size of your user data plus 10-20 GiB, and at least 24 GiB free to start. Leftovers of deleted data can make it larger. On exFAT or FAT32 drives, or when you copy the folder elsewhere, it can take the full size (about 119 GiB for the 128 GB model).
One UI backup, One UI reinstall and One UI restore were confirmed on a real tablet. You may have to sign in to your Samsung or Google account again after a restore. If you back up while the device is locked, the lock may not open after a restore. Remove the device lock before you back up. There was a report that a restore after ZUI -> OneUI9 -> ZUI worked, but the lock could not be opened. For now, don't trust the backup of this tool. A separate backup is recommended. A backup can only be restored to the tablet it came from. If you factory reset the tablet, update the system or change the bootloader lock after the backup, the data may not open and a reset may be needed.
The backup folder contains your personal data, so keep it somewhere safe. Restoring never writes to device identity, security key, lock state, boot firmware or partition table areas.
Before a restore the app compares the serial number stored in the tablet with the backup, and stops if it differs or can't be read. If a package would write to areas with security keys or device identity, such as persist, the app stops before anything is written.
The 9008 driver button at the top shows whether the driver is installed and can install it. The USB speed of the connected tablet is shown as well.
Packages with no file on GitHub or on your PC are no longer listed. Kernel Maker is not part of the Windows ZIP from 2.0 on.

## v1.7 자동 업데이트와 라이트 테마 수정

자동 업데이트: 실행할 때와 이후 6시간마다 공식 GitHub 릴리스를 확인합니다. 새 버전은 백그라운드에서 받아 SHA-256과 파일 구성을 확인합니다.
준비가 끝나면 안내 창에서 지금 다시 시작 또는 종료할 때 설치를 선택하세요. 고르지 않고 앱을 닫아도 새 버전이 설치됩니다. 설치나 다운로드 작업 중에는 안내하거나 교체하지 않습니다.
언어 설정, packages와 logs 폴더는 유지됩니다. 바뀐 파일의 이전 버전 한 벌은 .update 폴더의 backup에 보관합니다.
Flash 창이 여러 개 열려 있으면 마지막 창을 닫을 때 교체합니다. 쓰기 권한이 없는 폴더에서는 업데이트되지 않습니다.
1.6.1 이하에는 이 기능이 없으므로 1.7.0은 한 번 직접 받아 새 폴더에 풀어야 합니다.
Windows 라이트 테마에서 버튼이 흰색으로 바뀌어 글자가 보이지 않던 문제를 수정했습니다.

## v1.6.1 R12.2 강제 업데이트 지원

강제 업데이트에서 R12 078 + #49와 R12.2 + #60 패키지를 모두 지원합니다.
패키지마다 이미지 해시와 부팅 확인 값을 따로 고정하며, 설치 전에 목록의 이름과 커널 번호를 확인하세요.
R12.2 패키지는 별도로 공개되면 목록에 표시됩니다.
일부 버전에서만 검증되었습니다.
원칙적으로 데이터는 삭제되지 않지만, 검증하지 않은 기기는 초기화가 필요할 수도 있으니 백업을 권장합니다.

## v1.6 슬롯 A 부팅 성공 표시

모든 EDL 작업이 끝나면 재부팅 전에 슬롯 A에 부팅 성공 표시를 기록하고 다시 읽어 확인합니다.
스스로 이 표시를 하지 않는 롬은 7번 부팅한 뒤 슬롯 A가 부팅 불가로 바뀔 수 있습니다.
이미 설치한 기기는 롬에 맞는 커널을 EDL로 다시 설치하면 표시도 함께 기록됩니다.
슬롯 B가 활성 상태이거나 파티션 표가 예상과 다르면 기록하지 않고 작업 로그에 안내합니다. 설치 결과는 그대로 유지됩니다.

## v1.5 커널 목록

커널 설치에서 Original 또는 KSU를 선택하세요. 기존 9열 및 13열 KOTA3 서명 목록을 읽고 최신 버전을 먼저 표시합니다.
공개 릴리스에서 호환되는 커널을 자동으로 조회합니다. 버전 정보가 없으면 빌드 번호로 구분합니다.
V4는 Original #49, KSU Next #48입니다. R11.3 WQDB 전용은 r113, R11.3 일반과 R12 강제 업데이트 완료 기기는 r93입니다.
설치 기반은 마지막 EDL 이력을 기준으로 선택하세요. V4 설치 전 vbmeta 계열이 다르거나 확인할 수 없으면 기록을 중단합니다.
ROM과 커널의 버전은 별개입니다. 커널만 설치할 때 강제 업데이트를 사용하지 마세요.

## R12 078 + #49 / R12.2 + #60 비루팅 강제 업데이트 · 일부 버전 검증

일부 버전에서만 검증되었습니다. 원칙적으로 데이터는 삭제되지 않지만, 검증하지 않은 기기는 초기화가 필요할 수도 있으니 백업을 권장합니다.
R5~R12 및 Unknown 중 지원되는 두 가지 파티션 배치와 정상 부팅한 활성 A 슬롯만 허용합니다.
기존 KernelSU와 WQDB 구성은 선택한 패키지의 일반 비루팅 커널로 교체됩니다. 진행 중인 OTA 설치와 복원을 마치세요.
강제 업데이트 → 목록 선택 → 다운로드 및 검증 → EDL 플래싱 시작 순서로 진행합니다.
패키지는 목록에서 별도로 받습니다. R12 078과 R12.2는 오프라인에서도 packages 폴더에 해당 ZIP 또는 6개 조각을 넣고 강제 업데이트를 열면 표시됩니다.
앱과 패키지가 같은 드라이브라면 다운로드 전 52 GiB 이상의 여유를 권장합니다. 압축 해제 후 앱 드라이브에 25 GiB가 필요합니다.
9008 수동 연결은 모델을 자동으로 확인할 수 없습니다. TB371FC 한 대만 연결하세요.
원본 파티션은 자동 백업되지 않습니다. 중요한 자료는 PC 등에 직접 백업하세요.
설치 이미지 준비 후 한 번 더 확인하면 쓰기를 시작합니다. 완료까지 USB 연결과 전원을 유지하세요.
기록 후 전체 구간을 다시 읽어 검증합니다. 오류 시 초기화하지 말고 Recovery49 작업 파일과 로그를 보존하세요. 성공하거나 쓰기 전에 멈추면 작업 파일은 자동으로 지웁니다.
ADB로 시작하면 최대 3분간 부팅을 확인합니다. 수동 연결은 직접 부팅과 개인 파일을 확인하세요.
기록과 부팅 확인 후에도 이전 ROM이 표시될 때만 이전 OTA 패치 제거를 선택하세요.
기본 사용자로 잠금을 풀고 OTA 폴더의 대기 ZIP을 옮겨야 합니다. 모든 기존 OTA 패치가 제거됩니다.
새 ROM이 표시되거나 Unknown만 표시되면 제거 창을 닫으세요. 제거 요청 후 재부팅하면 ROM과 커널을 다시 확인하세요.

Checked on some versions only. Data is normally kept, but a tablet that was not checked may need a reset, so back up first.
Force update replaces the system and kernel with the standard nonroot kernel of the chosen package. Keep USB connected.
Original partitions are not backed up automatically. Verify boot, personal data and ROM after reboot.
Remove previous OTA patches only when an older ROM still appears after the new ROM was confirmed to start.

## v1.4.3 커널 버전과 설치 기반

- 커널 설치에서 Original과 KSU를 구분합니다. 지원하는 서명된 EDL과 공개 커널 OTA를 함께 조회합니다. 설치할 때는 서명 목록에 지정된 파일과 크기, 해시를 확인하고 TB371FC용 XML로 boot_a와 vbmeta_a만 준비합니다.
- 표시 버전은 패키지의 display_version 양의 정수 또는 GitHub 제목의 Optimized vN에서 읽습니다. 첫 공개판에 버전이 없고 다음 공개판이 V2인 경우에만 첫 버전을 V1으로 표시합니다. 정식 이미지와 일치하는 로컬 테스트 패키지는 같은 표시 버전을 쓸 수 있습니다. 빌드 번호로 버전을 추정하지 않습니다.
- Android USB 디버깅이 승인된 기기는 확인 창에서 vendor 크기를 읽어 기반 후보를 보여줍니다. 같은 크기의 기종별 구성은 구분할 수 없습니다. 실제 설치 이력에 맞게 선택하세요. 9008 모드에서는 자동 감지가 불가능합니다.
- OTA 저장소의 TB371FC_OneUI<버전>_R<버전>_EDL_Delta_Updater.zip은 단일 ZIP 기준으로 파일명과 내부 폴더명이 일치해야 하며, bases_manifest.json과 해당 XML이 필요합니다. 일반 Android OTA ZIP은 표시하지 않습니다. 보조 저장소는 자동 갱신 시 10분간 캐시합니다. 새로고침 버튼은 다시 조회합니다.


USB 진단 로그 · v1.4.1

파일 검증이나 EDL 설치를 시작하면 실행 폴더의 logs 폴더에 diagnostic-*.log가 생깁니다. 실행 폴더에 쓸 수 없으면 %LOCALAPPDATA%\TB371FC-Flash\logs, 이후 %TEMP%\TB371FC-Flash\logs 순서로 시도합니다. 작업 로그에서 ‘진단 로그’ 옆의 경로를 확인하세요. 2.0.5부터는 9008 전송 도구가 출력한 원문도 이 파일에 모두 남습니다. 2.0.6부터는 앱의 작업 로그 화면에도 나옵니다. 중단 시 해당 시도의 진단 파일을 첨부하세요. 원본 시리얼, 전체 USB 식별자와 사용자 경로는 진단 파일에 기록하지 않습니다. 실제 쓰기 로그 flash-*.log는 기존 위치에 별도로 저장됩니다.

Flash → 시스템 재설치 / 업데이트 EDL 플래싱 / 커널 설치
실행 파일 옆에 profiles, tools, driver 폴더를 유지하세요. 새 패키지 등록 방법은 GITHUB-등록.md를 참고하세요.

로컬 커널은 짧은 임시 경로에서 준비합니다. 검증 및 EDL 전환 전에 로더가 포트를 열지 않고 XML과 이미지 경로를 검사합니다.

실제 설치 기반과 서명된 커널 목록을 확인하세요. OTA 후에는 표시된 롬 버전만으로 기반을 판단할 수 없습니다.

https://github.com/arkinu19/TB371FC-Flash

ZIP 전체를 같은 폴더에 푼 뒤 실행하세요. tools와 driver 폴더를 옮기거나 삭제하지 마세요.

아래 정식 커널 복구 안내에서 연결 조건과 설치 기반 선택 방법을 확인하세요.

Flash 탭의 GitHub 펌웨어 목록을 앱 실행 시와 90초마다 갱신합니다. 수동 새로고침도 가능합니다.
기존 ZIP은 목록을 온라인에서 확인한 뒤 로컬에서 검증해 설치할 수 있습니다.
서명된 커널 EDL은 ADB 또는 이미 연결된 9008 포트에서 시작할 수 있습니다.
실제 설치 기반과 서명된 커널 목록을 확인하세요. OTA 후에는 표시된 롬 버전만으로 기반을 판단할 수 없습니다.
## 정식 커널로 복구 · v1.4.2

1. 진행 중인 OTA를 마치고 데이터를 백업하세요. 다른 Android 기기와 9008 장치를 분리하고 대상 TB371FC 한 대만 연결하세요.
2. Flash → 커널 설치 → GitHub Releases에서 해당 롬과 호환되는 정식 커널 EDL 패키지를 선택하세요. 기존 커널의 해시나 등록 여부는 확인하지 않습니다. 설치할 패키지의 서명, 이미지 해시와 파티션 기록 범위는 검증합니다.
3. 지원 기반이 하나면 자동으로 선택됩니다. 여러 개면 실제 전체 설치 이력에 맞는 기반을 직접 선택해야 합니다. OTA 후 표시된 롬 버전만으로는 기반을 판단할 수 없습니다. 잘못 선택하면 부팅되지 않을 수 있으므로 확실하지 않으면 중단하세요.
4. Android에서 시작할 때는 USB 디버깅을 승인하세요. 기종과 보드, 활성 A 슬롯, 부트로더 잠금, 부팅 완료 및 전원 상태를 확인합니다. 부트로더 잠금을 해제한 태블릿은 시스템 검증(AVB)이 켜져 있어야 설치할 수 있습니다. 이미 9008에 연결됐다면 기종과 활성 슬롯을 자동 확인할 수 없습니다. TB371FC와 A 슬롯을 직접 확인하고 확인 항목에 동의하세요. 선택한 기반의 boot_a와 vbmeta_a를 기록하는 동안 케이블을 분리하지 마세요.

기존 순정 커널 복원 메뉴(stock_kernel)는 ADB 승인 후에만 사용할 수 있습니다. 여러 기반이 있으면 직접 선택하세요.

새 펌웨어는 GitHub 릴리스에 tb371fc-flash-v1.json 및 모든 ZIP 조각이 올라오면 추가됩니다.
게시 방법은 https://github.com/arkinu19/TB371FC-OneUI9/tree/main/flasher 에서 확인하세요.

ADB, Fastboot, EDL 9008 연결 상태를 약 1초마다 확인합니다. 잠금과 해제 작업 중에는 자동 확인을 잠시 멈춥니다.
9008 드라이버가 없으면 상단의 '9008 드라이버 설치'를 누르고 관리자 권한을 승인하세요.
기기가 없을 때는 Windows에 등록된 드라이버를 확인합니다. 외부에서 설치했다면 '기기 확인'으로 즉시 갱신할 수 있습니다.
드라이버가 준비되어야 플래싱을 시작할 수 있습니다. 다운로드와 검증은 따로 진행할 수 있습니다.

플래싱 전 데이터를 백업하고 다른 Android 기기를 모두 분리하세요. 작업 중에는 케이블과 USB 포트를 바꾸지 마세요.
승인된 TB371FC는 ADB로 EDL 모드에 진입합니다. 전환 전후 USB 위치가 달라도 진행합니다.
9008 장치 한 대만 연결하세요. 전송 직전에 선택한 장치를 다시 확인합니다.
ADB 승인이 없으면 화면 안내에 따라 수동으로 연결하세요. 수동 9008에서는 모델을 자동 확인할 수 없습니다.
설치 전 확인 항목에서 TB371FC 한 대만 연결했는지 확인하세요. 백업과 복원에서는 화면에 표시되는 COM 포트를 30초 안에 승인해야 하며, 확인하지 않으면 전송하지 않습니다.

PC 검사, 9008 연결 대기, 기록 전 읽기에는 자동 시간 제한이 없습니다. 기록 전에는 작업 로그 오른쪽의 중단 버튼으로 취소할 수 있습니다. 이미 EDL에 진입했다면 기기가 9008 모드에 남을 수 있습니다. 90초 이후 연결 시 포트를 다시 확인하세요.
파티션을 쓰는 동안 60초간 진행률 변화가 없으면 경고를 표시합니다. 경고가 떠도 USB를 뽑거나 강제 종료하지 마세요.
도구가 종료되고 성공 기록이 확인된 경우에만 완료로 표시합니다. 실패하거나 결과가 불분명하면 저장 폴더의 flash-*.log를 확인하세요.
전송 완료 후에도 실제 부팅 상태는 기기에서 확인해야 합니다.

최초 설치 때 ZIP을 검증하고 압축을 풉니다. 변경이 없는 prepared-* 폴더는 다음 설치에서 재사용합니다. 펌웨어에 포함된 Windows 실행 파일을 사용하지 않습니다.
순정 커널 복원은 Android USB 디버깅 승인이 필요합니다. 전체 설치나 순정 ZUI
복구에는 데이터 삭제 위험이 있습니다. 장치에 쓰기 전 기존 ROM의 안내를 확인하세요.

Extract the entire ZIP. The GitHub list refreshes at startup and every 90 seconds.
To restore an official kernel after testing, choose a compatible signed kernel EDL package. Flash checks the target signature, image hashes and partition layout. It does not check the installed kernel hash or require prior registration. A single base is selected automatically. For multiple bases, select the original installation base yourself. Stop if unsure. A wrong base can prevent booting.

Finish pending updates, back up your data and disconnect all other devices. Android requires authorized USB debugging and active slot A. If the bootloader is unlocked, system verification (AVB) must be on. In 9008 mode, confirm the TB371FC model and active slot A yourself. The legacy stock kernel restore option requires authorized ADB.
Use Refresh to check sooner. Downloaded firmware cannot supply Windows tool executables.
Back up your data and disconnect all other Android devices. Keep the same USB port throughout.
Install the 9008 driver before flashing. Manual mode cannot identify the model. Make sure only one TB371FC is connected. Backup and restore also ask you to confirm the COM port within 30 seconds.
The 9008 wait is 90 seconds. The loader has a 60-second limit before partition writing begins.
During a write, a 60-second stall triggers a warning only. Keep USB connected and do not force quit.
Check flash-*.log if the result is uncertain, and check boot on the tablet after a successful transfer.

Bundled components
Android platform tools and libraries, Qualcomm USB driver and EDL tools, the TB371FC loader and libwinpthread are supplied separately from the Rust source.
The source repository lists the bundled files and build instructions.
