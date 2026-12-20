TB371FC Flash v1.4.2 / Windows x64

USB 진단 로그 · v1.4.1

파일 검증이나 EDL 설치를 시작하면 실행 폴더의 logs 폴더에 diagnostic-*.log가 생깁니다. 실행 폴더에 쓸 수 없으면 %LOCALAPPDATA%\TB371FC-Flash\logs, 이후 %TEMP%\TB371FC-Flash\logs 순서로 시도합니다. 작업 로그에서 ‘진단 로그’ 옆의 경로를 확인하세요. 중단 시 해당 시도의 진단 파일을 첨부하세요. 원본 시리얼, 전체 USB 식별자와 사용자 경로는 진단 파일에 기록하지 않습니다. 실제 쓰기 로그 flash-*.log는 기존 위치에 별도로 저장됩니다.

Flash → 시스템 재설치 / 업데이트 EDL 플래싱 / 커널 설치
실행 파일 옆에 profiles, tools, driver 폴더를 유지하세요. 새 패키지 등록 방법은 GITHUB-등록.md를 참고하세요.

로컬 커널은 짧은 임시 경로에서 준비합니다. 검증 및 EDL 전환 전에 로더가 포트를 열지 않고 XML과 이미지 경로를 검사합니다.

TB371FC Kernel Maker
1. TB371FC-KernelMaker.exe를 실행하면 work/kernel-v3 아래에서 boot.img, vbmeta.img, receipt.json이 갖춰진 폴더를 찾습니다. 다른 위치는 폴더 선택으로 지정합니다.
2. 목록에서 버전, 커널 종류, 빌드 번호, 설치 기반과 원본 경로를 확인합니다. 제작 가능은 입력 형식이 맞는다는 뜻입니다. AVB 검증을 마친 신뢰할 수 있는 빌드만 선택하세요.
3. 서명 및 패키지 만들기를 누르고 확인합니다. 기존 Windows 커널 목록 서명 키가 필요하며 키를 새로 만들지 않습니다. 결과는 packages/Test-Kernels에 따로 저장합니다.
4. Flash에서 열기를 누르면 해당 패키지가 선택됩니다. 생성과 열기만으로 기기에 기록하지 않습니다. 실제 전송은 별도 동의가 필요합니다.
실제 설치 기반과 서명된 커널 목록을 확인하세요. OTA 후에는 표시된 롬 버전만으로 기반을 판단할 수 없습니다.

https://github.com/arkinu19/TB371FC-Flash

ZIP 전체를 같은 폴더에 푼 뒤 실행하세요. tools와 driver 폴더를 옮기거나 삭제하지 마세요.

## 로컬 테스트 커널

Flash → 커널 설치 → 출처 → 테스트 커널 · 로컬에서 tb371fc-flash-v1.json과 .zip.001이 함께 있는 폴더 경로를 붙여넣고 새로고침합니다. [TEST] 표시의 종류, 빌드 번호, 설치 기반을 확인하고 병합 및 검증을 누릅니다. 검증 작업은 기기를 변경하지 않습니다. 설치는 별도의 EDL 확인이 필요합니다.

아래 정식 커널 복구 안내에서 연결 조건과 설치 기반 선택 방법을 확인하세요.

Flash 탭의 GitHub 펌웨어 목록을 앱 실행 시와 90초마다 갱신합니다. 수동 새로고침도 가능합니다.
기존 ZIP은 목록을 온라인에서 확인한 뒤 로컬에서 검증해 설치할 수 있습니다.
서명된 커널 EDL은 ADB 또는 이미 연결된 9008 포트에서 시작할 수 있습니다.
실제 설치 기반과 서명된 커널 목록을 확인하세요. OTA 후에는 표시된 롬 버전만으로 기반을 판단할 수 없습니다.
## 테스트 커널에서 정식 커널로 복구 · v1.4.2

1. 진행 중인 OTA를 마치고 데이터를 백업하세요. 다른 Android 기기와 9008 장치를 분리하고 대상 TB371FC 한 대만 연결하세요.
2. Flash → 커널 설치 → GitHub Releases에서 해당 롬과 호환되는 정식 커널 EDL 패키지를 선택하세요. 기존 커널의 해시나 등록 여부는 확인하지 않습니다. 설치할 패키지의 서명, 이미지 해시와 파티션 기록 범위는 검증합니다.
3. 지원 기반이 하나면 자동으로 선택됩니다. 여러 개면 실제 전체 설치 이력에 맞는 기반을 직접 선택해야 합니다. OTA 후 표시된 롬 버전만으로는 기반을 판단할 수 없습니다. 잘못 선택하면 부팅되지 않을 수 있으므로 확실하지 않으면 중단하세요.
4. Android에서 시작할 때는 USB 디버깅을 승인하세요. 기종과 보드, 활성 A 슬롯, 부트로더 잠금, 부팅 완료 및 전원 상태를 확인합니다. 이미 9008에 연결됐다면 기종과 활성 슬롯을 자동 확인할 수 없습니다. TB371FC와 A 슬롯을 직접 확인하고 동의 후 해당 COM 포트를 승인하세요. 선택한 기반의 boot_a와 vbmeta_a를 기록하는 동안 케이블을 분리하지 마세요.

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
대상 TB371FC 한 대만 연결했는지 확인하고 화면에 표시되는 COM 포트를 30초 안에 승인하세요. 확인하지 않으면 전송하지 않습니다.

9008 연결은 최대 90초 기다립니다. 로더 전송이 60초를 넘으면 파티션 쓰기를 시작하지 않습니다.
파티션을 쓰는 동안 60초간 진행률 변화가 없으면 경고를 표시합니다. 경고가 떠도 USB를 뽑거나 강제 종료하지 마세요.
도구가 종료되고 성공 기록이 확인된 경우에만 완료로 표시합니다. 실패하거나 결과가 불분명하면 저장 폴더의 flash-*.log를 확인하세요.
전송 완료 후에도 실제 부팅 상태는 기기에서 확인해야 합니다.

최초 설치 때 ZIP을 검증하고 압축을 풉니다. 변경이 없는 prepared-* 폴더는 다음 설치에서 재사용합니다. 펌웨어에 포함된 Windows 실행 파일을 사용하지 않습니다.
순정 커널 복원은 Android USB 디버깅 승인이 필요합니다. 전체 설치나 순정 ZUI
복구에는 데이터 삭제 위험이 있습니다. 장치에 쓰기 전 기존 ROM의 안내를 확인하세요.

Extract the entire ZIP. The GitHub list refreshes at startup and every 90 seconds.
To restore an official kernel after testing, choose a compatible signed kernel EDL package. Flash checks the target signature, image hashes and partition layout. It does not check the installed kernel hash or require prior registration. A single base is selected automatically. For multiple bases, select the original installation base yourself. Stop if unsure. A wrong base can prevent booting.

Finish pending updates, back up your data and disconnect all other devices. Android requires authorized USB debugging, a locked bootloader and active slot A. In 9008 mode, confirm the TB371FC model, active slot A and COM port yourself. The legacy stock kernel restore option requires authorized ADB.
Use Refresh to check sooner. Downloaded firmware cannot supply Windows tool executables.
Back up your data and disconnect all other Android devices. Keep the same USB port throughout.
Install the 9008 driver before flashing. Manual mode cannot identify the model. Confirm the correct COM port within 30 seconds.
The 9008 wait is 90 seconds. The loader has a 60-second limit before partition writing begins.
During a write, a 60-second stall triggers a warning only. Keep USB connected and do not force quit.
Check flash-*.log if the result is uncertain, and check boot on the tablet after a successful transfer.

Bundled components
Android platform tools and libraries, Qualcomm USB driver and EDL tools, the TB371FC loader and libwinpthread are supplied separately from the Rust source.
The source repository lists the bundled files and build instructions.
