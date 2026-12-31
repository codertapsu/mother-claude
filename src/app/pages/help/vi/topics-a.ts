import { HelpTopicSource } from '../help-model';

/*
 * Vietnamese Help (docs/I18N.md "Help"): the basics, your sessions and
 * phone & remote. Each topic has the same sections in the same order as its
 * English one in `help-topics.ts`; section ids, `where`, embeds and link
 * paths come from the English, only the link labels from here. `**bold**`
 * names a label as the Vietnamese interface shows it. Labels of the
 * operating system (macOS, iOS, Android, Windows) are given in Vietnamese
 * with the English in brackets, since the phone or computer may show either.
 */
const TOPICS: HelpTopicSource[] = [
  // ───────────────────────────────────────────────────────────── Cơ bản
  {
    id: 'getting-started',
    title: 'Bắt đầu',
    icon: 'sparkle',
    group: 'basics',
    summary: 'Cài đặt ứng dụng, kết nối với Claude Code và cấp các quyền cần thiết.',
    intro:
      'Mother Claude chạy trên máy tính nơi bạn dùng Claude Code. Ứng dụng hiện mọi phiên Claude Code trên máy đó, cho bạn điều khiển chúng, và đưa cùng bảng điều khiển ấy lên điện thoại của bạn.',
    keywords: [
      'cài đặt',
      'tải về',
      'thiết lập',
      'mở lần đầu',
      'chào mừng',
      'làm quen',
      'yêu cầu hệ thống',
      'đi tới',
      'tìm kiếm',
    ],
    sections: [
      {
        heading: 'Những gì bạn cần',
        points: [
          'Máy Mac chip Apple silicon, hoặc máy PC Windows (x64). Máy Mac chip Intel chưa được hỗ trợ.',
          '**Claude Code CLI** (`claude`), đã cài đặt và đăng nhập trên cùng máy tính. Mother Claude đọc các phiên của nó và dùng nó để bắt đầu phiên mới.',
          'Tùy chọn: `tmux`, để gõ vào các phiên chạy trong một khung tmux.',
        ],
      },
      {
        heading: 'Cài đặt trên máy Mac',
        steps: [
          'Tải tệp `.dmg` từ trang **Releases** của dự án.',
          'Mở tệp đó và kéo **Mother Claude** vào thư mục Applications.',
          'Mở Mother Claude.',
        ],
        tips: [
          'Ứng dụng cho Mac đã được ký và công chứng (notarized), nên macOS mở nó như mọi ứng dụng khác.',
        ],
      },
      {
        heading: 'Cài đặt trên Windows',
        steps: [
          'Tải tệp `…-setup.exe` từ trang **Releases** của dự án (hoặc tệp `.msi` để cài đặt có quản lý).',
          'Chạy tệp đó.',
          'Nếu SmartScreen cảnh báo, chọn **Thông tin thêm** (More info), rồi **Vẫn chạy** (Run anyway).',
          'Mở Mother Claude.',
        ],
        notes: ['SmartScreen cảnh báo vì bộ cài cho Windows chưa được ký.'],
      },
      {
        heading: 'Cấp quyền Truy cập toàn bộ ổ đĩa trên máy Mac',
        where: 'desktop',
        intro:
          'macOS bảo vệ thư mục nơi Claude Code lưu các phiên. Lần đầu bạn mở ứng dụng, màn hình **Chào mừng đến với Mother Claude** sẽ xin quyền **Truy cập toàn bộ ổ đĩa** (Full Disk Access). Windows không cần bước nào như vậy.',
        steps: [
          'Nhấp **Mở Cài đặt hệ thống**.',
          'Trong Quyền riêng tư & Bảo mật › Truy cập toàn bộ ổ đĩa (Privacy & Security › Full Disk Access), tìm **Mother Claude**. Nếu không thấy trong danh sách, nhấp **+** và thêm nó; **Hiện ứng dụng trong Finder** cho biết ứng dụng nằm ở đâu.',
          'Bật công tắc của nó. macOS có thể yêu cầu bạn thoát rồi mở lại ứng dụng.',
          'Quay lại và nhấp **Kiểm tra lại**.',
          'Nhấp **Tiếp tục tới bảng điều khiển →**.',
        ],
        tips: [
          '**Để sau** vẫn cho bạn vào, nhưng ứng dụng không đọc được các phiên của bạn và một biểu ngữ sẽ hiện cho đến khi bạn làm xong. Bạn có thể quay lại bất cứ lúc nào trong **Máy tính › Máy Mac này**: **Quyền** mở danh sách các quyền.',
          'Quyền Mạng cục bộ (Local Network) là tùy chọn: khi macOS hỏi Mother Claude có được tìm thiết bị trên mạng cục bộ không, hãy nhấp **Cho phép** (Allow) để điện thoại của bạn kết nối được tới nó.',
        ],
        links: [{ label: 'Mở trang Máy tính', path: '/computers' }],
      },
      {
        heading: 'Làm quen với ứng dụng',
        points: [
          'Trên ứng dụng máy tính, thanh bên có ba nhóm. **Công việc**: **Phiên**, **Hộp thư** và **Nhóm**. **Kết nối**: **Máy tính**, **Điện thoại & thiết bị**, **Phiên bắt đầu ở nơi khác**, **Trình duyệt** và **HTTP API**. **Quản lý**: **Tài khoản**, **Bản sao lưu**, **Quyền** và **Cài đặt**. **Trợ giúp** nằm ở dưới cùng.',
          'Nơi nào có nhiều trang sẽ hiện chúng thành các thẻ dưới tên của nó: **Phiên**, **Tác tử**, **Dự án** và **Đã lên lịch**; **Nhóm**, **Mẫu quy trình** và **Công suất**; **Máy tính**: **Tổng quan**, **Đồng bộ mã nguồn**, **Hoạt động** và **Tùy chọn**; **Tài khoản**: **Tài khoản**, **Mức dùng** và **Thay đổi gần đây**. **Cài đặt** mở **Công cụ cho Claude Code** ở một trang riêng.',
          'Trên điện thoại, các thẻ ở dưới cùng là **Phiên**, **Hộp thư**, **Nhóm** và **Thêm**. **Thêm** có các nơi còn lại dưới cùng những tiêu đề đó, **Kết nối** và **Quản lý**, rồi đến **Trợ giúp**, mỗi mục kèm một dòng cho biết tình trạng của nó hoặc nó dùng để làm gì.',
          'Chấm ở cuối thanh bên (ở trên cùng trên điện thoại) cho biết trạng thái kết nối. **Trực tiếp** nghĩa là cập nhật đến ngay khi có.',
          'Nút bên cạnh đổi giao diện giữa tối, sáng và theo hệ thống. **Cài đặt › Hiển thị** còn có ngôn ngữ, màu nhấn và nền.',
          'Lần đầu, một ghi chú ngắn **Chào mừng đến với Mother Claude** giải thích cách ứng dụng hoạt động. Nhấn **Đã hiểu** để đóng nó.',
        ],
      },
      {
        heading: 'Đi tới…',
        intro:
          '**Đi tới…** tìm mọi thứ chỉ với vài chữ trong tên của nó: một phiên trên bất kỳ máy tính nào của bạn, một dự án, một máy tính, một trang, một phần của **Cài đặt** hoặc một chủ đề trợ giúp.',
        steps: [
          'Nhấn ⌘K trên máy Mac (Ctrl+K trên Windows), hoặc **Đi tới…** ở đầu thanh bên; trên điện thoại, nút tìm kiếm ở trên cùng.',
          'Gõ vài chữ: trong tên của phiên, dự án, thư mục hay nhánh của nó; trong tên một trang (tên tiếng Anh và tên cũ cũng được); trong tên một chủ đề trợ giúp.',
          'Di chuyển bằng ↑ và ↓, rồi nhấn Enter để mở mục đang chọn. Esc để đóng.',
        ],
        points: [
          'Những gì bạn vừa mở hiện trước, và đứng đầu danh sách khi bạn chưa gõ gì.',
          'Một dự án mở cài đặt của nó; một máy tính khác mở các phiên của nó.',
          'Có thể gõ không dấu: “sao luu” tìm được “sao lưu”.',
        ],
      },
      {
        heading: 'Bước tiếp theo',
        points: [
          'Bắt đầu một phiên bằng nút **Phiên mới** trên trang **Phiên**: phiên bắt đầu ở đó được điều khiển hoàn toàn.',
          'Ghép nối điện thoại trên ứng dụng máy tính, trong **Điện thoại & thiết bị**.',
          'Để trả lời các phiên bạn bắt đầu trong terminal hay VS Code, hãy cài plugin Mother Claude trong **Phiên bắt đầu ở nơi khác**.',
        ],
        links: [
          { label: 'Mở trang Phiên mới', path: '/new' },
          { label: 'Xem “Dùng trên điện thoại”', path: '/help/phone' },
          { label: 'Xem “Phiên bắt đầu ở nơi khác”', path: '/help/foreign-sessions' },
        ],
      },
    ],
  },
  {
    id: 'good-to-know',
    title: 'Điều nên biết',
    icon: 'book',
    group: 'basics',
    summary: 'Cách Mother Claude hoạt động, và những giới hạn nên biết.',
    intro:
      'Đôi điều về cách Mother Claude nối máy tính của bạn với điện thoại, và những gì nó làm được hay không làm được.',
    keywords: [
      'giới hạn',
      'hạn chế',
      'giữ máy thức',
      'ngủ',
      'máy tính xách tay',
      'từng tin nhắn',
      'một nơi điều khiển',
      'ưu tiên cục bộ',
      'quyền riêng tư',
    ],
    sections: [
      { heading: 'Tóm tắt', embed: 'limitations' },
      {
        heading: 'Phiên do Mother Claude chạy, và các phiên khác',
        intro:
          'Mother Claude chỉ điều khiển hoàn toàn được một phiên khi chính nó đã bắt đầu phiên đó: phiên như vậy **thuộc Mother Claude**. Phiên bạn bắt đầu trong terminal, VS Code, JetBrains hay Claude Desktop là phiên bắt đầu ở nơi khác. Bạn luôn xem được chúng, và có thể trả lời, nhắn tin cho chúng qua plugin Mother Claude hoặc tmux.',
        points: [
          'Phiên thuộc Mother Claude nhận tin nhắn, hình ảnh, quyết định duyệt, lệnh đổi mô hình, mức nỗ lực và chế độ, lệnh ngắt và lệnh gạch chéo; câu trả lời của Claude hiện ra từng chữ.',
          '**Tiếp tục ở đây** biến bất kỳ phiên nào thành phiên thuộc Mother Claude. Phiên vẫn đang chạy ở nơi khác tiếp tục ở đây thành phiên mới, một bản sao; phiên đã kết thúc thì tiếp tục ngay tại chỗ.',
          'Huy hiệu của mỗi phiên cho biết bạn điều khiển được nó đến đâu: **Toàn quyền**, **Qua hooks**, **Qua tmux**, **Thử nghiệm** hoặc **Chỉ xem**. Chạm vào huy hiệu để xem những gì dùng được và vì sao.',
        ],
        links: [
          { label: 'Xem “Tin nhắn và điều khiển”', path: '/help/messaging' },
          { label: 'Xem “Phiên bắt đầu ở nơi khác”', path: '/help/foreign-sessions' },
        ],
      },
      {
        heading: 'Những gì ở lại trên máy tính của bạn',
        points: [
          'Phiên, bản ghi và token của bạn ở lại trên máy tính của bạn. Mother Claude không có dịch vụ đám mây nào.',
          'Mỗi điện thoại đã ghép nối có khóa riêng, và bạn có thể thu hồi từng thiết bị một cách riêng lẻ.',
          'Mother Claude không bao giờ sửa cài đặt Claude Code của bạn. Plugin của nó được cài và gỡ bằng chính các lệnh `claude plugin` của Claude Code.',
          'Nó chỉ ghi vào thư mục của Claude Code khi bạn yêu cầu: thêm tài khoản thư mục, di chuyển, sao chép hay xóa cuộc trò chuyện, sao chép tùy chỉnh, khôi phục hoặc kéo về một bản sao lưu.',
        ],
      },
      {
        heading: 'Thao tác rủi ro vẫn do bạn quyết định',
        intro:
          'Một số thao tác là **nguy hiểm**: chúng cho Claude chạy mà không cần duyệt, hoặc thay đổi cài đặt vượt ra ngoài một yêu cầu.',
        points: [
          'Ví dụ: chuyển một phiên sang **Bỏ qua quyền**, ghi nhớ một câu trả lời cho cả một dự án hay mọi nơi, lưu quy tắc “luôn cho phép” vào tệp cài đặt, cho phép một lệnh gọi công cụ bị đánh dấu nguy hiểm, gỡ bỏ hoặc xóa phiên, và gửi phím thô vào terminal.',
          'Ứng dụng máy tính luôn làm được các thao tác này. Điện thoại chỉ làm được sau khi bạn cho phép trên ứng dụng máy tính, trong **Điện thoại & thiết bị**, riêng cho mạng ở nhà và cho internet.',
        ],
        links: [{ label: 'Xem “Truy cập qua internet và thiết bị”', path: '/help/internet' }],
      },
    ],
  },
  {
    id: 'settings',
    title: 'Cài đặt và cập nhật',
    icon: 'settings',
    group: 'settings',
    summary: 'Thông báo, giao diện, kết nối và cập nhật phần mềm.',
    intro:
      'Cài đặt chứa những gì bạn đặt một lần: thông báo, giao diện và kết nối của thiết bị này, cùng các công cụ của Mother Claude cho Claude Code. Trong ứng dụng máy tính, Cài đặt còn có cập nhật phần mềm; các quyền macOS nằm trong **Máy tính › Máy Mac này**.',
    keywords: [
      'tùy chọn',
      'giao diện',
      'chế độ tối',
      'chế độ sáng',
      'cập nhật',
      'nâng cấp',
      'phiên bản',
    ],
    sections: [
      {
        heading: 'Trong Cài đặt có gì',
        terms: [
          {
            term: 'Thông báo',
            text: 'Thông báo đẩy cho thiết bị này, các sự kiện sẽ báo cho bạn, và cảnh báo trong ứng dụng.',
          },
          {
            term: 'Giới hạn sử dụng',
            text: 'Tạm dừng các phiên khi gần chạm giới hạn của gói và tiếp tục chúng sau khi giới hạn được đặt lại, cùng các phiên chính bạn đã tạm dừng.',
          },
          {
            term: 'Các phiên làm việc cùng nhau',
            text: 'Cho các phiên đọc, nhắn tin, hỏi và khởi động lẫn nhau mà không cần hỏi, cùng các quyền bạn đã ghi nhớ cho việc đó.',
          },
          {
            term: 'Bỏ qua quyền',
            text: 'Không bao giờ hỏi các phiên chạy ở chế độ này, kể cả về những lệnh rủi ro mà Claude Code vẫn hỏi.',
          },
          {
            term: 'Hiển thị',
            text: 'Ngôn ngữ, giao diện (**Tối**, **Sáng** hoặc **Theo hệ thống**), màu nhấn và nền.',
          },
          {
            term: 'Claude Code',
            text: '**Công cụ cho Claude Code**: một dòng cho biết tình trạng của chúng, mở trang riêng của chúng, nơi **Cài đặt** ở trên cùng đưa bạn quay lại.',
          },
          {
            term: 'Kết nối',
            text: 'Máy chủ, cách thiết bị này kết nối, thiết bị có được thực hiện thao tác nguy hiểm không, và cập nhật trực tiếp.',
          },
          {
            term: 'Ứng dụng Màn hình chính',
            text: 'Mã dùng một lần cho ứng dụng trên Màn hình chính của iPhone (chỉ thiết bị đã ghép nối).',
          },
          {
            term: 'Khởi động và thoát',
            text: 'Khởi động Mother Claude khi bạn đăng nhập, trong khay hệ thống, và hỏi trước khi thoát (chỉ ứng dụng máy tính).',
          },
          {
            term: 'Cập nhật phần mềm',
            text: 'Phiên bản mới của ứng dụng (chỉ ứng dụng máy tính).',
          },
          { term: 'Giới thiệu', text: 'Phiên bản và **Trợ giúp**.' },
        ],
        links: [{ label: 'Mở trang Cài đặt', path: '/settings' }],
      },
      {
        heading: 'Ngôn ngữ, giao diện và màu sắc',
        steps: [
          'Mở **Cài đặt** (trên điện thoại, trong **Thêm**).',
          'Trong **Hiển thị**, chọn **Ngôn ngữ**: **English** hoặc **Tiếng Việt**. Toàn bộ ứng dụng đổi ngay.',
          'Chọn **Giao diện**: **Tối** (mặc định), **Sáng**, hoặc **Theo hệ thống** để theo máy tính hay điện thoại của bạn.',
          'Chọn một **Màu nhấn**, và một **Nền**: **Chuẩn**, **Nửa đêm**, **Đen** (đen tuyền, dịu mắt trên màn hình OLED) hoặc **Ấm**.',
        ],
        tips: [
          'Trên ứng dụng máy tính, nút ở cuối thanh bên cũng đổi được giao diện.',
          'Mỗi thiết bị giữ lựa chọn riêng: ứng dụng máy tính và điện thoại của bạn có thể khác nhau.',
          'Một số nội dung vẫn bằng tiếng Anh dù bạn chọn ngôn ngữ nào: những gì dịch vụ của ứng dụng máy tính tự viết (thông báo lỗi, lý do trên trang **Công suất**, các quyết định trong cuộc trò chuyện, thông báo trên điện thoại) và tiện ích trình duyệt.',
        ],
      },
      {
        heading: 'Mức dùng gói đã chuyển sang Tài khoản',
        intro:
          'Cài đặt không còn mục **Mức dùng gói**. Tần suất đọc mức dùng gói Claude của bạn giờ là **Đọc mức dùng mỗi** trên **Tài khoản › Mức dùng**, cạnh phần cho biết mỗi gói còn lại bao nhiêu.',
        links: [
          { label: 'Mở trang Mức dùng', path: '/accounts/usage' },
          {
            label: 'Xem “Tần suất đọc mức dùng”',
            path: '/help/accounts',
            fragment: 'how-often-usage-is-read',
          },
        ],
      },
      {
        heading: 'Các kết nối và Bản sao lưu đã chuyển ra thanh bên',
        intro:
          'Cài đặt không còn mục **Các kết nối**, và **Tài khoản** không còn thẻ **Bản sao lưu**. **Điện thoại & thiết bị**, **Phiên bắt đầu ở nơi khác**, **Trình duyệt** và **HTTP API** giờ là những nơi riêng trong nhóm **Kết nối** ở thanh bên, còn **Bản sao lưu** nằm trong nhóm **Quản lý**; trên điện thoại, chúng nằm trong **Thêm**, dưới cùng những tiêu đề đó. Các liên kết và dấu trang cũ vẫn mở được chúng.',
      },
      {
        heading: 'Cập nhật ứng dụng',
        where: 'desktop',
        intro:
          'Ứng dụng máy tính tìm phiên bản mới mỗi khi khởi động. Khi có bản sẵn sàng, **Có bản cập nhật** hiện ở cuối thanh bên.',
        steps: [
          'Nhấp **Có bản cập nhật**, hoặc mở **Cài đặt › Cập nhật phần mềm**.',
          'Để kiểm tra lại ngay, nhấp **Kiểm tra cập nhật**.',
          'Đọc ghi chú phát hành.',
          'Nhấp **Tải về & cài đặt**.',
          'Chờ trong lúc ứng dụng hiện **Đang tải về…**, **Đang cài…** và **Đã cài bản cập nhật — đang khởi động lại…**. Ứng dụng tự khởi động lại.',
        ],
        notes: [
          'Trên Windows, ứng dụng đóng lại trong lúc cài bản cập nhật.',
          'Sau khi khởi động lại, HTTP API tắt cho đến khi bạn bật lại nó: **HTTP API**.',
        ],
      },
      {
        heading: 'Khởi động khi bạn đăng nhập',
        where: 'desktop',
        intro:
          'Một máy tính mà sau khi khởi động lại không ai mở Mother Claude, như máy dựng mã hay máy tính để bàn ở nhà, có thể tự khởi động ứng dụng, không cửa sổ, để điện thoại và các máy tính khác của bạn vẫn kết nối được.',
        steps: [
          'Mở **Cài đặt** trong ứng dụng máy tính.',
          'Trong **Khởi động và thoát**, bật **Khởi động Mother Claude khi bạn đăng nhập, trong khay hệ thống**.',
        ],
        points: [
          'Lần tới khi bạn đăng nhập vào máy, Mother Claude khởi động mà không có cửa sổ, chỉ có biểu tượng trong khay hệ thống (thanh menu trên máy Mac), và vẫn phục vụ điện thoại cùng các máy tính khác của bạn như thường.',
          'Trên Windows, nhấp biểu tượng để hiện cửa sổ, hoặc nhấp chuột phải để chọn **Mở Mother Claude** và **Thoát Mother Claude**. Trên máy Mac, nhấp biểu tượng trên thanh menu và chọn **Mở Mother Claude**.',
          'Đóng cửa sổ vẫn giữ ứng dụng chạy trong khay hệ thống; **Thoát Mother Claude** mới thoát hẳn.',
          'Mở Mother Claude lần nữa khi nó đang chạy sẽ đưa cửa sổ của nó lên trước: không bao giờ có bản thứ hai chạy cùng lúc.',
          'Tùy chọn này tắt cho đến khi bạn bật, và tắt nó sẽ gỡ ứng dụng khỏi danh sách khởi động của máy. Trên Windows, **Trình quản lý tác vụ › Ứng dụng khởi động** cũng tắt được: khi đó **Cài đặt** sẽ báo, và bật lại ở đây sẽ cho ứng dụng khởi động như cũ.',
        ],
      },
      {
        heading: 'Hỏi trước khi thoát',
        where: 'desktop',
        intro:
          'Thoát Mother Claude sẽ ngắt kết nối điện thoại và các máy tính khác của bạn, và các phiên do ứng dụng khởi động sẽ không nhận được tin nhắn cho đến khi bạn mở lại. Vì vậy ứng dụng hỏi trước.',
        points: [
          'Trên máy Mac, **⌘Q**, **⌘W** và nút đóng cửa sổ sẽ hỏi **Thoát Mother Claude?** trước; trên Windows là nút đóng và **Alt+F4**. Chọn **Thoát** hoặc **Hủy**.',
          'Câu hỏi cho biết có bao nhiêu phiên do Mother Claude khởi động đang làm việc.',
          'Tùy chọn này bật cho đến khi bạn tắt: **Cài đặt › Khởi động và thoát › Hỏi trước khi thoát**.',
          '**Thoát Mother Claude** trong khay hệ thống, và việc khởi động lại sau khi cập nhật, sẽ thoát mà không hỏi.',
        ],
      },
      {
        heading: 'Kết nối',
        points: [
          '**Kết nối** cho biết máy chủ mà thiết bị này dùng, cách nó kết nối, nó có được thực hiện thao tác nguy hiểm không, và trạng thái cập nhật trực tiếp.',
          'Nhấn **Kết nối lại** để kết nối lại ngay.',
          'Trong ứng dụng máy tính, **Ghép nối điện thoại** mở **Điện thoại & thiết bị**. Trên điện thoại, **Hủy ghép nối thiết bị này** gỡ điện thoại đó.',
        ],
        links: [{ label: 'Xem “Dùng trên điện thoại”', path: '/help/phone' }],
      },
    ],
  },

  // ─────────────────────────────────────────────────── Phiên của bạn
  {
    id: 'sessions',
    title: 'Danh sách phiên',
    icon: 'sessions',
    group: 'sessions',
    summary:
      'Mọi phiên Claude Code trên máy tính của bạn, phiên đó đang làm gì, và cách tìm một phiên.',
    intro:
      'Trang **Phiên** liệt kê mọi phiên Claude Code trên máy tính của bạn đang chạy hoặc có hoạt động trong 24 giờ qua, bất kể thứ gì đã bắt đầu nó: terminal, VS Code, JetBrains, Claude Desktop, một tác vụ nền hay chính Mother Claude. Các thẻ còn lại, **Tác tử**, **Dự án** và **Đã lên lịch**, hiện các tác tử đang làm việc, mọi dự án trên ổ đĩa và mọi lời nhắc đã lên lịch.',
    keywords: [
      'danh sách',
      'bộ lọc',
      'trạng thái',
      'ứng dụng',
      'môi trường',
      'dự án',
      'tác tử',
      'đồng đội',
      'tìm phiên',
      'cài đặt dự án',
      'bên cạnh danh sách',
      'bàn phím',
      'ghim',
      'đã ghim',
    ],
    sections: [
      {
        heading: 'Danh sách được nhóm thế nào',
        terms: [
          {
            term: 'Cần bạn',
            text: 'Một yêu cầu cấp quyền, câu hỏi hoặc kế hoạch đang chờ bạn. Mục cũ nhất đứng đầu.',
          },
          { term: 'Đang làm việc', text: 'Claude đang xử lý một lượt, hoặc phiên đang khởi động.' },
          {
            term: 'Đã ghim',
            text: 'Các phiên bạn đã ghim, dù chúng đang làm gì — kể cả phiên đã kết thúc từ lâu. Phiên cần bạn, đang làm việc hoặc sẽ tiếp tục đứng trước, rồi đến phiên rảnh, cuối cùng là phiên đã kết thúc; trong mỗi nhóm, theo thứ tự bạn ghim. Chúng chỉ hiện ở đây.',
          },
          {
            term: 'Sẽ tiếp tục',
            text: 'Lượt đã kết thúc, nhưng việc mà lượt đó bắt đầu vẫn đang chạy, hoặc một lần đánh thức đã hẹn sẽ đánh thức phiên. Phiên chưa xong.',
          },
          { term: 'Rảnh', text: 'Đang chờ tin nhắn tiếp theo của bạn.' },
          { term: 'Vừa kết thúc', text: 'Đã kết thúc, thất bại hoặc bị dừng trong 24 giờ qua.' },
        ],
      },
      {
        heading: 'Đọc thẻ phiên',
        points: [
          'Mỗi thẻ cho biết trạng thái, việc Claude đang làm lúc này, và các nhãn cho nơi phiên chạy, mô hình, mức nỗ lực, chế độ, tác tử, ngữ cảnh và chi phí.',
          'Khi có một yêu cầu đơn giản đang chờ, bạn có thể trả lời ngay trên thẻ. Nếu không, nhấn **Xem xét**.',
          'Chạm vào tên phiên để mở trang của phiên.',
          'Khi có nhiều tài khoản Claude, một nhãn màu ghi tên tài khoản.',
        ],
      },
      {
        heading: 'Ghim các phiên bạn hay làm việc',
        steps: [
          'Nhấn vào ghim ở cuối hàng trên cùng của thẻ (khi dùng chuột, ghim hiện ra lúc bạn trỏ vào thẻ), hoặc mở phiên và chọn **⋮ › Ghim lên đầu**.',
          'Phiên chuyển vào mục **Đã ghim** trên trang **Phiên**, ngay dưới **Cần bạn** và **Đang làm việc**. Nhấn ghim lần nữa, hoặc **⋮ › Bỏ ghim**, để đưa nó về chỗ cũ.',
        ],
        points: [
          'Mother Claude giữ các ghim, nên chúng giống nhau trên máy tính và trên điện thoại của bạn.',
          'Ô tìm kiếm và các bộ lọc cũng áp dụng cho phiên đã ghim.',
        ],
      },
      {
        heading: 'Phiên mở bên cạnh danh sách',
        intro:
          'Trên màn hình rộng, từ 1280 điểm ảnh trở lên, phiên bạn mở từ **Phiên**, **Tác tử** hoặc **Hộp thư** hiện bên cạnh danh sách thay vì thế chỗ nó. Địa chỉ của phiên vẫn là của riêng nó, nên dấu trang, nút **Quay lại** của trình duyệt và thông báo vẫn mở phiên như trước.',
        points: [
          'Phiên đang mở được đánh dấu trong danh sách. Mở phiên khác thì phiên đó thế chỗ bên cạnh danh sách, còn danh sách vẫn ở nguyên chỗ bạn để.',
          '**✕** ở góc trên bên trái của phiên, hoặc phím **Esc**, đóng phiên và trả lại toàn bộ chiều rộng cho danh sách.',
          'Cửa sổ hẹp hơn, hoặc điện thoại, mở phiên trên trang riêng của nó.',
        ],
        tips: [
          'Trên bàn phím, **↓** và **↑** di chuyển trong danh sách, **Enter** mở mục bạn đang ở; từ ô **Tìm phiên**, **↓** đi vào danh sách.',
        ],
      },
      {
        heading: 'Ngay lúc này',
        intro:
          'Hàng trên cùng đếm những gì đang diễn ra: phiên **đang làm việc**, phiên **sẽ tiếp tục**, **tác tử đang chạy**, phiên **cần bạn**, và chi phí từ đầu ngày. Mỗi phần là một lối tắt.',
        points: [
          'Bên cạnh là mức dùng gói Claude của bạn, cho khung 5 giờ và cả tuần. Chạm vào để mở **Tài khoản › Mức dùng**: mọi khung của mọi tài khoản, kèm thời điểm đặt lại.',
          'Chi phí là ước tính, tính từ nửa đêm.',
        ],
      },
      {
        heading: 'Tìm một phiên',
        steps: [
          'Gõ vào ô **Tìm phiên**.',
          'Chọn **Đang chạy**, **Cần bạn** hoặc **Tất cả**.',
          'Thu hẹp kết quả bằng **Mọi ứng dụng** (ứng dụng mà phiên chạy trong đó: CLI, VS Code, JetBrains, Claude Desktop…) và **Mọi dự án**, và khi có nhiều tài khoản hay máy tính, bằng **Mọi tài khoản** và **Mọi máy tính**.',
          'Nhấn **Hiện các phiên đã kết thúc** để thêm các phiên trước đó (trang chuyển sang **Tất cả**); **Tải thêm** đi xa hơn về trước.',
        ],
        tips: ['Khi không có kết quả nào, **Xóa bộ lọc** hiện lại mọi thứ.'],
      },
      {
        heading: 'Các phiên bị dừng do khởi động lại',
        intro:
          'Một phiên đang chạy khi máy tính của bạn hoặc Mother Claude khởi động lại sẽ ở lại trên trang **Phiên**, trong nhóm **Bị dừng do khởi động lại**, cho đến khi bạn tiếp tục hoặc bỏ qua nó. Thẻ của phiên cho biết điều gì đã dừng nó.',
        steps: [
          'Nhấn **Tiếp tục** trên thẻ: phiên làm tiếp từ chỗ nó dừng, với mô hình, mức nỗ lực và chế độ quyền mà nó đã chạy, và trang của phiên mở ra.',
          'Hoặc nhấn **Bỏ qua** để bỏ nó khỏi danh sách; **Bỏ qua tất cả** làm vậy cho cả nhóm. Cuộc trò chuyện vẫn còn: **Hiện các phiên đã kết thúc** và ô tìm kiếm vẫn tìm thấy nó.',
        ],
        points: [
          'Khi chỉ Mother Claude khởi động lại (một bản cập nhật, hoặc khi bạn thoát ứng dụng), chỉ các phiên do nó chạy được giữ lại: các phiên trong terminal hay trình soạn thảo vẫn chạy tiếp mà không cần nó.',
          'Trong **Đang chạy** và **Cần bạn**, một dòng cho biết có bao nhiêu phiên như vậy; **Hiển thị** mở chúng.',
          'Để chúng tự rời danh sách sau một số ngày, hãy mở **Cài đặt › Danh sách phiên**. Theo mặc định, chúng ở lại cho đến khi bạn tiếp tục hoặc bỏ qua.',
        ],
        links: [{ label: 'Mở Cài đặt', path: '/settings', fragment: 'session-list' }],
      },
      {
        heading: 'Chọn nhiều phiên',
        steps: [
          'Nhấn **Chọn**.',
          'Đánh dấu các phiên bạn muốn, hoặc nhấn **Chọn tất cả** để lấy mọi phiên khớp với tìm kiếm và bộ lọc.',
          'Nhấn **Xóa N…** hoặc **Di chuyển hoặc sao chép N…**.',
          'Nhấn **Xong** khi bạn đã làm xong.',
        ],
        links: [{ label: 'Xem “Di chuyển, sao chép và xóa”', path: '/help/move-data' }],
      },
      {
        heading: 'Dự án',
        intro:
          '**Dự án**, một thẻ của **Phiên**, liệt kê mọi thư mục dự án có cuộc trò chuyện, trong mọi tài khoản: có bao nhiêu cuộc trò chuyện, bao nhiêu đang chạy, dung lượng và hoạt động gần nhất.',
        points: [
          'Menu của một dự án mở cài đặt của nó, mở thư mục của nó trên ổ đĩa (ứng dụng máy tính), sao chép đường dẫn, di chuyển hay sao chép dự án, hoặc xóa nó.',
          '**Chọn** để chọn nhiều dự án và xóa, di chuyển hay sao chép chúng cùng lúc.',
          'Dự án đã xóa nằm trong **Đã xóa gần đây** trong bảy ngày, kèm **Hoàn tác**. Mục này hiện ba lần xóa mới nhất; **Xem tất cả** mở mọi lần xóa trên **Tài khoản › Thay đổi gần đây**.',
        ],
        links: [{ label: 'Mở trang Dự án', path: '/projects' }],
      },
      {
        heading: 'Cài đặt của một dự án',
        intro:
          'Các cài đặt riêng của một dự án nằm chung trong một bảng: nhấn **⚙** trên dòng của dự án trong **Dự án**, hoặc **Cài đặt dự án…** trong menu **⋮** của một phiên. Mỗi phần được thay đổi ở đây như trên trang riêng của nó.',
        terms: [
          {
            term: 'Tài khoản',
            text: 'Tài khoản mà phiên mới trong thư mục của dự án chạy dưới: của riêng dự án, hoặc mặc định. Cùng các quy tắc với **Tài khoản › Mặc định › Theo dự án**.',
          },
          {
            term: 'Trên từng máy tính',
            text: 'Vị trí của dự án trên các máy tính khác của bạn, qua các thư mục dùng chung (**Máy tính › Tùy chọn**).',
          },
          {
            term: 'Đồng bộ mã nguồn',
            text: 'Mã nguồn của dự án có được giữ giống nhau trên một máy tính khác hay không, kèm **Đồng bộ ngay** và **Tắt**.',
          },
          {
            term: 'Khi chuyển máy',
            text: 'Cách mã nguồn được chuyển đi và đặt vào, những gì Claude được nhờ chạy sau khi chuyển, các tệp git bỏ qua đi kèm, các máy tính giữ bản sao phiên của dự án, và bật đồng bộ mã nguồn.',
          },
          {
            term: 'Giới hạn nhóm',
            text: 'Số phiên vai trò mà các nhóm của dự án chạy cùng lúc và số tiền dự án được tiêu mỗi ngày, kèm số tiền đã tiêu hôm nay.',
          },
        ],
        notes: [
          'Các phần về máy tính hiện khi **Máy tính** đang được dùng. Trên điện thoại, những gì chỉ ứng dụng máy tính thay đổi được sẽ hiện giá trị hiện tại và nói rõ điều đó.',
        ],
      },
      {
        heading: 'Tác tử',
        intro:
          '**Tác tử**, một thẻ của **Phiên**, hiện mọi tác tử con, tác tử quy trình, shell nền và trình giám sát đang chạy, nhóm theo phiên.',
        points: [
          'Chạm vào một tác tử để đọc bản ghi riêng của nó, cập nhật trực tiếp trong lúc nó chạy. Shell hoặc trình giám sát thì hiện đầu ra của nó.',
          'Bạn có thể dừng một tác tử khi phiên của nó cho phép.',
          'Con số trên **Tác tử** đếm số tác tử đang chạy.',
          '**Đồng đội**, bên dưới, liệt kê những gì các nhóm tác tử của chính Claude Code trong các phiên tương tác của bạn đã báo: một đồng đội đang rảnh, một tác vụ được tạo hoặc đã xong. Mother Claude chỉ quan sát chúng; đó không phải nhóm của Mother Claude.',
        ],
        links: [
          { label: 'Mở trang Phiên', path: '/' },
          { label: 'Mở trang Tác tử', path: '/agents' },
        ],
      },
    ],
  },
  {
    id: 'session-page',
    title: 'Trang của một phiên',
    icon: 'file',
    group: 'sessions',
    summary: 'Trò chuyện, tác tử, thay đổi và thông tin của một phiên, cùng menu của nó.',
    intro:
      'Chạm vào một phiên để mở trang của nó. Phần trên cùng hiện tên, trạng thái và việc Claude đang làm lúc này. Bên dưới là bốn thẻ: **Trò chuyện**, **Tác tử**, **Thay đổi** và **Thông tin**.',
    keywords: ['bản ghi', 'cuộc trò chuyện', 'khác biệt', 'thẻ', 'trình đơn', 'trạng thái'],
    sections: [
      {
        heading: 'Phần đầu trang',
        points: [
          'Mũi tên ở góc trên bên trái đưa bạn về trang **Phiên**; khi phiên mở bên cạnh danh sách trên màn hình rộng, đó là **✕**, để đóng phiên. Dòng dưới tên cho biết Claude đang làm gì, ví dụ công cụ nó đang chạy, và đã bao lâu.',
          'Hàng kế tiếp cho biết phiên chạy ở đâu và được kết nối thế nào (ví dụ **VS Code · Qua hook**), rồi đến mô hình, chế độ quyền và mức nỗ lực, mức dùng ngữ cảnh và chi phí.',
          'Chạm vào một nhãn để thay đổi nó. Nhãn nào không đổi được sẽ giải thích lý do khi bạn chạm vào.',
          'Một phiên do Mother Claude chạy mà lúc khởi động chưa có sẵn **Bỏ qua quyền** sẽ khởi động lại khi bạn chuyển nó sang chế độ đó: cuộc trò chuyện vẫn tiếp tục, giữ nguyên mô hình và mức nỗ lực. Không làm được khi Claude đang làm việc hoặc công việc nền của phiên đang chạy.',
          'Với vai trò của một nhóm, danh sách chế độ quyền cho biết vai trò giữ những chế độ nào: chế độ bạn chọn vẫn áp dụng khi vai trò khởi động lại. **Lập kế hoạch** chỉ dành cho phiên này.',
          '**⋮** mở menu của phiên: những việc bạn có thể làm với phiên.',
        ],
      },
      {
        heading: 'Ý nghĩa của trạng thái',
        terms: [
          { term: 'Đang làm việc', text: 'Claude đang xử lý một lượt.' },
          { term: 'Cần bạn', text: 'Một yêu cầu cấp quyền, câu hỏi hoặc kế hoạch đang chờ bạn.' },
          {
            term: 'Việc chạy nền',
            text: 'Lượt đã kết thúc, nhưng việc mà lượt đó bắt đầu (tác tử, shell, trình giám sát) vẫn đang chạy. Phiên vẫn nhận tin nhắn như một phiên đang rảnh.',
          },
          {
            term: 'Đã lên lịch',
            text: 'Một lần đánh thức đã hẹn hoặc một tác vụ đã lên lịch sẽ đánh thức phiên. Trang cho biết khi nào.',
          },
          { term: 'Rảnh', text: 'Đang chờ tin nhắn tiếp theo của bạn.' },
          { term: 'Đang khởi động', text: 'Claude đang khởi động.' },
          { term: 'Đã kết thúc', text: 'Phiên đã kết thúc. Bạn có thể tiếp tục nó.' },
          { term: 'Thất bại', text: 'Phiên dừng vì gặp lỗi.' },
          { term: 'Đã dừng', text: 'Phiên đã bị dừng.' },
        ],
        tips: [
          'Phiên nào tự tiếp tục sẽ ghi rõ trên trang của nó, cùng điều gì sẽ dừng nó (ví dụ đóng VS Code).',
        ],
      },
      {
        heading: 'Trò chuyện',
        points: [
          'Cuộc trò chuyện: tin nhắn của bạn, câu trả lời của Claude, các công cụ nó đã chạy và kết quả.',
          'Phiên do Mother Claude chạy hiện câu trả lời từng chữ. Phiên bắt đầu ở nơi khác hiện mỗi tin nhắn khi tin nhắn đó hoàn tất.',
          '**Tải tin cũ hơn** hiện các tin nhắn trước đó.',
          'Yêu cầu duyệt, câu hỏi và kế hoạch đang chờ hiện phía trên ô soạn tin, lần lượt từng mục.',
        ],
        links: [{ label: 'Xem “Tin nhắn và điều khiển”', path: '/help/messaging' }],
      },
      {
        heading: 'Tác tử',
        points: [
          '**Đang chạy**, ở trên cùng, là những gì đang làm việc lúc này: shell nền và trình giám sát trước, rồi tác tử con dạng cây, rồi các lượt chạy quy trình cùng các giai đoạn của chúng.',
          '**Hoàn tất**, ở bên dưới, là những gì đã xong, mới nhất ở trước. Chỉ vài mục gần nhất hiện ra; **Hiện tất cả** cho thấy phần còn lại.',
          'Chạm vào một tác tử để đọc bản ghi của nó, hoặc bấm **Đầu ra** để xem một tác vụ nền đã in ra những gì. Bạn có thể dừng một mục khi phiên cho phép.',
        ],
      },
      {
        heading: 'Thay đổi',
        points: [
          'Các thay đổi git của phiên. **Chưa commit** hiện phần việc chưa được commit; **Cả nhánh** hiện mọi thứ kể từ khi nhánh tách khỏi nhánh mặc định.',
          'Hiện các tệp dạng **Danh sách** hoặc **Cây**, và thay đổi của một tệp ở dạng **Gộp** hoặc **Tách đôi**.',
          '**Làm mới** đọc lại các thay đổi.',
        ],
      },
      {
        heading: 'Thông tin',
        terms: [
          {
            term: 'Phiên',
            text: 'Tên, trạng thái, id, dự án và thư mục, đường dẫn bản ghi, nơi phiên chạy, tài khoản Claude, nhánh và pull request. Đường dẫn nào cũng có **Sao chép đường dẫn**.',
          },
          {
            term: 'Mô hình và mức dùng',
            text: 'Mô hình, chế độ quyền, mức nỗ lực, ultracode, suy nghĩ, chế độ nhanh, chi phí và token.',
          },
          {
            term: 'Mức dùng gói',
            text: 'Gói của tài khoản mà phiên đang dùng, kèm **Làm mới**. Trong ứng dụng máy tính, **Đổi trong Tài khoản › Mức dùng** để đặt tần suất đọc mức dùng.',
          },
          {
            term: 'Từ đây bạn có thể',
            text: 'Những gì dùng được với phiên này, và nút khắc phục từng giới hạn.',
          },
          { term: 'Máy chủ MCP', text: 'Các máy chủ MCP của một phiên do Mother Claude chạy.' },
        ],
        tips: [
          'Thông tin chứa những gì đã biết về phiên; những việc bạn có thể làm với phiên nằm trong menu của phiên. Trong ứng dụng máy tính, **Hiện trong Finder** hoặc **Hiện trong File Explorer** cạnh đường dẫn bản ghi mở thư mục chứa nó.',
        ],
      },
      {
        heading: 'Menu của phiên',
        intro:
          'Nhấn **⋮** ở góc trên bên phải. Menu có những mục áp dụng cho phiên này, chia thành bốn nhóm:',
        terms: [
          {
            term: 'Tiếp tục',
            text: '**Tiếp tục ở đây** tiếp quản một phiên mà Mother Claude không chạy, kèm các tùy chọn khởi chạy; khi phiên vẫn đang chạy ở nơi khác, **Tiếp tục ở đây, thành phiên mới** cho bạn điều khiển một bản sao từ đây. **Đưa về máy Mac này** (hoặc **máy PC này**) đưa về một phiên đang chạy trên máy khác. **Đổi tài khoản…** chạy phiên bằng một tài khoản Claude khác, **Tiếp tục trên tài khoản khác…** cho phiên bắt đầu ở nơi khác. **Tiếp tục trên máy tính khác…** chuyển phiên, cùng mã nguồn của nó, sang một máy tính khác của bạn; **Giữ bản sao trên…** giữ một bản sao ở đó sau mỗi lượt.',
          },
          {
            term: 'Sắp xếp',
            text: '**Đổi tên…** (với phiên VS Code, tên mới chỉ hiện trong Mother Claude), **Di chuyển hoặc sao chép…** cuộc trò chuyện, hoặc cả dự án của nó với **Di chuyển hoặc sao chép dự án này…**, sang một tài khoản khác hay một kho lưu trữ, và **Xóa…**, có bảy ngày để hoàn tác.',
          },
          {
            term: 'Phiên này',
            text: 'Trên điện thoại, **Thông báo** của phiên (**Theo dõi**, **Mặc định** hoặc **Tắt tiếng**) và **Báo cho tôi khi lượt này xong** trong lúc phiên làm việc. **Tạm dừng phiên này**, vào một thời điểm an toàn, và **Tiếp tục** khi phiên đã tạm dừng. **Xem terminal**, những gì terminal của phiên đang hiện (phiên tmux và tác vụ nền), kèm các phím để trả lời hộp thoại đang mở ở đó; **Mở trong VS Code**; **Thông tin phiên**, tức thẻ **Thông tin**; và lệnh `claude --resume …`, mà **Sao chép** đưa vào bộ nhớ tạm.',
          },
          {
            term: 'Tiến trình của phiên',
            text: '**Dừng**, **Khởi động lại** và **Gỡ bỏ** của một tác vụ nền. **Gỡ bỏ** cần ứng dụng máy tính, hoặc một thiết bị được phép thực hiện thao tác nguy hiểm.',
          },
        ],
        tips: [
          'Với phiên của máy tính khác, menu bỏ qua những việc chỉ máy đó làm được (đổi tài khoản, di chuyển, sao chép, xóa phiên), và có ghi rõ điều đó.',
        ],
      },
    ],
  },
  {
    id: 'messaging',
    title: 'Tin nhắn và điều khiển',
    icon: 'send',
    group: 'sessions',
    summary:
      'Gửi tin nhắn và tệp, Gửi ngay, lên lịch lời nhắc, ngắt hoặc tạm dừng phiên, và đổi mô hình, mức nỗ lực, chế độ.',
    intro:
      'Những gì bạn làm được với một phiên tùy vào việc ai đã bắt đầu nó. Phiên do Mother Claude bắt đầu (gọi là phiên **thuộc Mother Claude**) được điều khiển hoàn toàn. Phiên bắt đầu ở nơi khác được kết nối qua plugin Mother Claude hoặc tmux, hoặc được tiếp quản bằng **Tiếp tục ở đây**.',
    keywords: [
      'thuộc mother claude',
      'phiên bên ngoài',
      'ô soạn tin',
      'chỉnh hướng',
      'hàng đợi',
      'đang chờ',
      'rẽ nhánh',
      'lệnh gạch chéo',
      'đính kèm',
      'hình ảnh',
      'ảnh',
      'kích thước đầy đủ',
      'phóng to',
      'lên lịch',
      'hẹn giờ',
      'gửi sau',
      'nhắc',
      'hằng ngày',
      'hằng tuần',
      'tạm dừng',
      'đã tạm dừng',
      'chạy tiếp',
      'thời điểm an toàn',
    ],
    sections: [
      {
        heading: 'Bạn điều khiển được phiên đến đâu',
        intro:
          'Mỗi phiên có một huy hiệu cho biết cách nó được kết nối. Chạm vào để xem những gì dùng được và vì sao.',
        terms: [
          {
            term: 'Điều khiển đầy đủ',
            text: 'Do Mother Claude bắt đầu (từ **Phiên mới** hoặc **Tiếp tục ở đây**). Mọi thứ hoạt động ngay, và câu trả lời hiện ra từng chữ.',
          },
          {
            term: 'Qua hook',
            text: 'Bắt đầu trong terminal, VS Code, JetBrains hay Claude Desktop và được kết nối qua plugin Mother Claude. Yêu cầu duyệt hoạt động; tin nhắn đến tay Claude ở điểm dừng kế tiếp.',
          },
          { term: 'Qua tmux', text: 'Chạy trong một khung tmux; Mother Claude gõ vào đó.' },
          {
            term: 'Thử nghiệm',
            text: 'Một tác vụ nền (`claude --bg`), được gõ vào qua terminal của nó. Có thể không hoạt động ổn định.',
          },
          {
            term: 'Chỉ xem',
            text: 'Bạn xem được nhưng không điều khiển được. **Tiếp tục ở đây** sẽ tiếp quản nó.',
          },
        ],
        links: [{ label: 'Xem “Phiên bắt đầu ở nơi khác”', path: '/help/foreign-sessions' }],
      },
      {
        heading: 'Gửi tin nhắn',
        steps: [
          'Mở phiên và ở lại thẻ **Trò chuyện**.',
          'Gõ vào ô **Nhắn cho Claude…**.',
          'Nhấn **Gửi** (hoặc Enter trên bàn phím).',
        ],
        tips: [
          'Shift+Enter thêm dòng mới. Trên điện thoại, Enter thêm dòng mới, nên hãy dùng **Gửi**. Cmd+Enter hoặc Ctrl+Enter luôn gửi đi.',
          'Bản nháp được giữ riêng cho từng phiên cho đến khi gửi đi. Nếu gửi không được, nội dung vẫn còn: **Thử lại** sẽ gửi lại.',
        ],
      },
      {
        heading: 'Gửi trong lúc Claude làm việc',
        intro:
          'Bạn không cần chờ hết lượt. Trong phiên do Mother Claude chạy, tin nhắn bạn gửi khi Claude đang làm việc sẽ được Claude đọc ngay khi bước hiện tại kết thúc (một lệnh, một lần sửa tệp), ngay trong lượt đó.',
        steps: [
          'Trong lúc Claude làm việc, gõ tin nhắn của bạn.',
          'Nhấn **Gửi**. Tin nhắn chờ phía trên ô soạn tin, kèm nhãn **sau bước hiện tại**.',
          'Để Claude đọc ngay, nhấn **Gửi ngay** trên tin nhắn đang chờ (hoặc **Gửi ngay** cạnh **Gửi** trước khi gửi).',
        ],
        points: [
          '**Gửi ngay** khiến Claude đọc tin nhắn tức thì: Claude Code dừng bước đang làm, hoặc chuyển bước đó sang chạy nền, để nhận tin nhắn của bạn.',
          'Nhấn **✕** trên một tin nhắn đang chờ để rút lại trước khi Claude đọc.',
          'Trong phiên bắt đầu ở nơi khác, tin nhắn chờ đến lần gọi công cụ kế tiếp của Claude hoặc đến cuối lượt (**chờ bước kế tiếp**). **Ngắt & gửi** sẽ ngắt lượt và gửi tin nhắn.',
        ],
      },
      {
        heading: 'Lên lịch một lời nhắc',
        intro:
          'Để Mother Claude gửi một lời nhắc cho phiên vào lúc sau: một lần (chẳng hạn sau 2 giờ), hằng ngày, vào những ngày đã chọn trong tuần, hoặc theo một biểu thức cron. Mother Claude tự giữ giờ, nên không tốn gì cho đến khi lời nhắc được gửi đi.',
        steps: [
          'Gõ lời nhắc vào ô soạn tin (hoặc để trống và viết ở bước sau).',
          'Nhấn nút đồng hồ cạnh **Gửi**.',
          'Ở mục **Khi nào**, chọn **Một lần** (chẳng hạn chạm **Sau 2 giờ**, hoặc chọn ngày và giờ), **Hằng ngày**, **Hằng tuần** (kèm các ngày) hoặc **Cron**.',
          'Kiểm tra thời điểm hiện bên dưới, rồi nhấn **Lên lịch**.',
        ],
        points: [
          'Phiên hiện một nhãn có hình đồng hồ ở phía trên, chẳng hạn **Lời nhắc sau 2 giờ**, và thẻ của phiên trong danh sách Phiên cũng vậy. Chạm vào nhãn để xem các lời nhắc đã lên lịch, và để **Sửa**, **Tạm dừng**, **Gửi ngay** hoặc **Gỡ bỏ** từng lời nhắc.',
          'Nếu đến giờ mà phiên đang ở giữa một lượt, lời nhắc chờ tối đa một giờ để lượt kết thúc, rồi vẫn được gửi: Claude đọc nó sau bước hiện tại. Khi phiên đang tạm dừng (do bạn, hoặc vì gần chạm giới hạn sử dụng), lời nhắc chờ đến khi phiên được chạy tiếp.',
          'Phiên đã kết thúc sẽ được tiếp tục với lời nhắc, như khi nhấn **Tiếp tục**. Với vai trò của một nhóm, lời nhắc chờ khi vai trò chưa khởi động được: nhóm của nó đang tạm dừng, hoặc chưa còn chỗ cho nó.',
          'Giờ hằng ngày, hằng tuần và cron là giờ địa phương của máy đang chạy phiên. Khi thiết bị của bạn ở múi giờ khác, biểu mẫu sẽ cho biết múi giờ đó.',
          'Nếu lúc đó Mother Claude không chạy (máy tắt hoặc đang ngủ), lời nhắc một lần vẫn được gửi trong vòng một ngày, còn lời nhắc lặp lại trong vòng 15 phút; muộn hơn, nó được ghi là **Bị lỡ** và lời nhắc lặp lại chờ đến lần kế tiếp.',
          'Lời nhắc không gửi được sẽ hiện lý do trong danh sách, và một thông báo cho bạn biết.',
        ],
        tips: [
          'Biểu thức cron có năm trường: phút, giờ, ngày trong tháng, tháng và ngày trong tuần. `0 9 * * 1-5` là 9:00 từ thứ Hai đến thứ Sáu; `*/30 * * * *` là mỗi 30 phút. Chạm vào một ví dụ để bắt đầu từ đó.',
        ],
      },
      {
        heading: 'Mọi lời nhắc đã lên lịch ở một nơi',
        intro:
          '**Phiên › Đã lên lịch** liệt kê các lời nhắc đã lên lịch của mọi phiên, trên máy tính này và trên các máy tính khác của bạn.',
        steps: [
          'Mở **Phiên** và chọn thẻ **Đã lên lịch**.',
          'Tìm lời nhắc. Chúng được chia thành **Đã đến giờ**, **Sắp tới**, **Tạm dừng** và **Hoàn tất**, lời nhắc sớm nhất đứng trước.',
          'Nhấn **Sửa** để đổi lời nhắc hoặc thời điểm của nó, hoặc **Tạm dừng**, **Tiếp tục**, **Gửi ngay** hay **Gỡ bỏ…**.',
        ],
        points: [
          'Mỗi lời nhắc ghi tên phiên của nó (chạm vào tên để mở phiên) và dự án; lời nhắc của máy tính khác ghi thêm tên máy đó.',
          '**Đã đến giờ** chứa lời nhắc tới giờ trong lúc phiên của nó đang bận hoặc đang tạm dừng: lời nhắc được gửi khi lượt kết thúc hoặc khi phiên được chạy tiếp.',
          '**Lên lịch mới** hỏi phiên trước, rồi đến lời nhắc và thời điểm.',
          'Máy tính khác tự giữ và gửi lời nhắc của các phiên trên máy đó: những gì bạn thay đổi được gửi tới máy đó, nên máy phải đang trực tuyến.',
        ],
      },
      {
        heading: 'Đính kèm ảnh và tệp',
        steps: [
          'Nhấn nút máy ảnh để thêm ảnh, hoặc nút kẹp giấy để đính kèm tệp.',
          'Chọn các tệp.',
          'Viết tin nhắn và nhấn **Gửi**.',
        ],
        points: [
          'Bạn cũng có thể dán ảnh chụp màn hình, hoặc ảnh hay tệp đã sao chép, vào ô tin nhắn (Ctrl+V; ⌘V trên máy Mac), hoặc thả tệp vào đó.',
          'Phiên do Mother Claude chạy nhận ảnh ngay trong tin nhắn; ảnh được thu nhỏ còn tối đa 2048 pixel.',
          'Các tệp khác, và mọi tệp gửi tới phiên bắt đầu ở nơi khác, được tải lên rồi đưa cho Claude dưới dạng đường dẫn tệp.',
          'Nhấn **✕** trên ảnh thu nhỏ để bỏ nó trước khi gửi.',
          'Chạm vào một ảnh trong cuộc trò chuyện để xem ở kích thước đầy đủ. Ảnh lớn mở ra vừa với cửa sổ: **Kích thước thật** (hoặc chạm vào ảnh) hiện từng điểm ảnh, và bạn di chuyển quanh ảnh bằng cách cuộn hoặc kéo. **Đóng**, phím Esc hoặc chạm ra ngoài ảnh để quay lại.',
        ],
      },
      {
        heading: 'Lệnh gạch chéo và đường dẫn tệp',
        points: [
          'Gõ `/` để mở danh sách lệnh. `/model`, `/effort`, `/mode` và `/rename` mở bộ chọn tương ứng; `/clear` và `/compact` sẽ hỏi trước.',
          'Gõ `@` để điền nhanh một đường dẫn tệp trong dự án.',
          'Lệnh gạch chéo dùng được trong phiên do Mother Claude chạy và trong phiên tmux. Trong tmux, mọi lệnh trừ các lệnh thông dụng (như `/compact`, `/clear`, `/model` và `/effort`) đều cần một thiết bị được phép thực hiện thao tác nguy hiểm.',
        ],
        links: [
          {
            label: 'Xem “Phiên trong tmux”',
            path: '/help/foreign-sessions',
            fragment: 'sessions-in-tmux',
          },
        ],
      },
      {
        heading: 'Ngắt Claude',
        steps: ['Trong lúc Claude làm việc, nhấn **Ngắt** bên dưới ô soạn tin.'],
        points: [
          'Trong phiên bắt đầu ở nơi khác, nút ghi **Ngắt ở công cụ kế tiếp**: lệnh ngắt có hiệu lực ở lần gọi công cụ kế tiếp của Claude, chứ không phải giữa chừng một câu.',
          'Khi có đúng một yêu cầu cấp quyền đang chờ, **Từ chối & gửi làm góp ý** từ chối nó và gửi nội dung bạn viết làm lý do; **Xếp sau yêu cầu này** gửi tin nhắn của bạn sau yêu cầu đó.',
        ],
      },
      {
        heading: 'Tạm dừng một phiên',
        intro:
          'Tạm dừng sẽ dừng một phiên vào một thời điểm an toàn và giữ nó dừng cho đến khi bạn cho chạy tiếp. Không mất gì cả: khi phiên chạy tiếp, Claude được báo chính xác những gì đã dừng.',
        steps: [
          'Nhấn **Tạm dừng** cạnh **Ngắt** bên dưới ô soạn tin, hoặc **Tạm dừng phiên này** trong menu **⋮**, kể cả giữa các lượt.',
          'Nếu có việc đang chạy, Mother Claude cho bạn xem trước: bước Claude đang làm, câu trả lời nó đang chờ, các tác tử nền, quy trình và lệnh nền của nó. Nhấn **Tạm dừng sau bước này** (hoặc **Tạm dừng**), hoặc **Tạm dừng ngay**.',
          'Để chạy tiếp, nhấn **Tiếp tục** trên trang của phiên, hoặc gửi cho nó một tin nhắn.',
        ],
        points: [
          'Phiên do Mother Claude chạy dừng khi bước hiện tại (một lệnh, một lần sửa tệp) xong, không bao giờ dừng giữa chừng. Phiên bắt đầu ở nơi khác dừng ở lần gọi công cụ kế tiếp, qua plugin Mother Claude hoặc khung tmux của nó. **Tạm dừng ngay** cắt ngang bước đó, và Claude được dặn kiểm tra xem bước ấy đã xong chưa.',
          'Trong lúc chờ thời điểm đó, phiên hiện **Đang tạm dừng…** cùng bước nó đang chờ; **Đừng tạm dừng** hủy việc tạm dừng.',
          'Các tác tử nền và quy trình của phiên do Mother Claude chạy có thể làm xong việc của chúng (kết quả chờ đến lúc chạy tiếp) hoặc dừng cùng phiên (Claude được dặn khởi động lại chúng). Phiên bắt đầu ở nơi khác để chúng làm xong. Lệnh nền vẫn tiếp tục chạy.',
          'Trong lúc tạm dừng, không gì bắt đầu một lượt mới: một lần đánh thức `/loop`, một tác vụ cron hay một kết quả chạy nền đều bị dừng và được giữ lại cho lúc chạy tiếp, các lời nhắc đã lên lịch của phiên chờ, và các phiên khác không nhắn tin cho nó được.',
          'Các tin nhắn đang chờ sau lượt của phiên (những tin bạn gửi trong lúc nó làm việc) cũng được giữ lại, để chúng không bắt đầu một lượt mới, và đến với phiên khi phiên làm tiếp, sau phần báo những gì đã dừng. Nếu một trong số đó có hình ảnh, hoặc đến từ một thiết bị không được phép thực hiện thao tác nguy hiểm, thì tất cả vẫn nằm trong hàng chờ: lượt chúng bắt đầu bị dừng ngay, nội dung của chúng vẫn ở trong cuộc trò chuyện, và Claude được báo khi làm tiếp. Tin nhắn gửi tới phiên bắt đầu ở nơi khác vẫn ở chỗ cũ.',
          'Cuộc trò chuyện, các tệp và danh sách việc cần làm của phiên giữ nguyên. **Tiếp tục**, hoặc một tin nhắn bạn gửi, cho Claude biết những gì đã dừng, và Claude làm tiếp từ đó.',
          'Một phiên đang tạm dừng mà tiến trình đã kết thúc (chẳng hạn khi Mother Claude khởi động lại) vẫn tạm dừng sau **Tiếp tục tại đây**: nhấn **Tiếp tục**, hoặc gửi cho nó một tin nhắn, để nó làm tiếp. Nếu Claude Code kết thúc trước khi nhận tin nhắn đó, phiên vẫn tạm dừng và giữ nguyên mọi thứ đã giữ.',
          'Nếu **Tiếp tục** không liên lạc được với phiên (chẳng hạn thư mục của nó không còn), phiên vẫn tạm dừng, giữ nguyên mọi thứ đã giữ và cho biết lý do: hãy thử lại khi liên lạc được với nó.',
          'Phiên đang tạm dừng hiện **Tạm dừng** trong danh sách Phiên và trên trang của nó, cả trên các máy tính khác của bạn, và **Cài đặt › Giới hạn sử dụng** trên máy đang chạy phiên liệt kê nó. Bạn cũng có thể tạm dừng từ đây một phiên trên máy tính khác của bạn.',
        ],
      },
      {
        heading: 'Đổi mô hình, mức nỗ lực hoặc chế độ',
        steps: [
          'Mở phiên.',
          'Chạm vào nhãn mô hình, chế độ hoặc mức nỗ lực: ở thẻ **Trò chuyện** ngay phía trên ô tin nhắn, ở các thẻ khác trong hàng trên cùng.',
          'Chọn giá trị mới.',
        ],
        terms: [
          { term: 'Hỏi trước', text: 'Hỏi trước khi sửa tệp và chạy lệnh.' },
          { term: 'Chấp nhận chỉnh sửa', text: 'Sửa tệp được thực hiện luôn; chạy lệnh thì hỏi.' },
          { term: 'Lập kế hoạch', text: 'Lập kế hoạch trước, không thay đổi gì.' },
          { term: 'Tự động', text: 'Một bộ phân loại quyết định việc gì cần đến bạn.' },
          {
            term: 'Bỏ qua quyền',
            text: 'Không bao giờ hỏi, trừ vài lệnh rủi ro mà chính Claude Code dừng lại (**Quyền** cho biết cách tắt cả những câu hỏi đó). Nguy hiểm: chỉ dùng được trong ứng dụng máy tính, hoặc trên thiết bị được phép thực hiện thao tác nguy hiểm.',
          },
        ],
        points: [
          'Các mô hình là những gì Claude Code, hoặc ChatGPT, cung cấp cho tài khoản của bạn: một mô hình mới có trong danh sách ngay khi chúng biết đến nó.',
          'Mức nỗ lực đi từ **Thấp** qua **Trung bình**, **Cao** và **Rất cao** đến **Tối đa**. Ultracode và suy nghĩ có công tắc riêng trong phiên do Mother Claude chạy.',
          'Phiên bắt đầu ở nơi khác không đổi được mô hình hay mức nỗ lực qua plugin. Phiên tmux nhận `/model` và `/effort`, và các lệnh này cũng đổi giá trị mặc định của bạn cho phiên mới.',
        ],
      },
      {
        heading: 'Tiếp tục tại đây',
        intro:
          '**Tiếp tục ở đây** biến một phiên thành phiên do Mother Claude chạy, với toàn quyền điều khiển.',
        steps: [
          'Mở phiên.',
          'Nhấn **⋮**.',
          'Trong nhóm **Tiếp tục**, chọn **Tiếp tục ở đây**, hoặc **Tiếp tục ở đây, thành phiên mới** với phiên vẫn đang chạy ở nơi khác.',
          'Để chọn mô hình, mức nỗ lực hoặc chế độ, mở **Tùy chọn khởi chạy (mô hình · mức nỗ lực · chế độ)**.',
          'Nhấn **Tiếp tục ở đây** (hoặc **Tiếp tục ở đây, thành phiên mới**).',
        ],
        points: [
          'Phiên vẫn đang chạy ở nơi khác sẽ tiếp tục ở đây thành phiên mới: bạn điều khiển một bản sao với id mới, còn bản gốc vẫn tiếp tục chạy ở chỗ cũ.',
          'Phiên đã kết thúc sẽ tiếp tục ngay tại chỗ. Gõ tin nhắn vào phiên đó cũng có tác dụng như vậy: nút gửi của nó ghi **Tiếp tục**.',
          'Vai trò của một nhóm đang chạy tiếp tục với đúng vai trò đó, theo thiết lập của nhóm: chế độ quyền, mô hình và mức nỗ lực, chỉ dẫn của vai trò và các công cụ của nhóm.',
          'Một phiên Mother Claude đã chạy trước khi khởi động lại (chẳng hạn sau một bản cập nhật) mà vẫn còn chạy thì không nhận tin nhắn từ đây được. Bên dưới cuộc trò chuyện của nó, **Tiếp tục ở đây…** làm tiếp chính phiên đó: tiến trình cũ của nó dừng trước, kèm những gì nó còn đang làm, và Claude được báo điều gì đã dừng cùng tin nhắn tiếp theo của bạn.',
          'Nếu cuộc trò chuyện bắt đầu trên một máy tính khác, có thể bạn sẽ được yêu cầu chọn thư mục của nó trên máy này trước.',
        ],
        notes: [
          'Mỗi lúc chỉ điều khiển một cuộc trò chuyện từ một nơi: vừa gõ trong VS Code hay terminal vừa gõ ở đây sẽ tách nó làm hai.',
          'Từ điện thoại, việc này chỉ làm được trong các thư mục mà Claude Code đã tin cậy trên máy tính của bạn.',
        ],
        links: [
          {
            label: 'Xem “Tiếp tục cuộc trò chuyện từ máy tính khác”',
            path: '/help/backup',
            fragment: 'continue-a-conversation-from-another-computer',
          },
        ],
      },
    ],
  },
  {
    id: 'approvals',
    title: 'Yêu cầu duyệt và Hộp thư',
    icon: 'inbox',
    group: 'sessions',
    summary:
      'Trả lời yêu cầu cấp quyền, câu hỏi và kế hoạch từ mọi phiên, và sửa những gì đã ngừng hoạt động.',
    intro:
      'Khi Claude cần bạn, một thẻ sẽ hiện ra: phía trên ô soạn tin trên trang của phiên, trên thẻ của phiên trong danh sách, và trong **Hộp thư**, nơi gom mọi thứ đang chờ bạn: yêu cầu của mọi phiên và mọi máy tính, cùng những gì cần sửa.',
    keywords: [
      'quyền',
      'cho phép',
      'ghi nhớ',
      'từ chối',
      'duyệt',
      'câu hỏi',
      'kế hoạch',
      'nguy hiểm',
      'đang chờ',
    ],
    sections: [
      {
        heading: 'Hộp thư',
        points: [
          '**Cần bạn** liệt kê những gì bạn trả lời được từ đây, cũ nhất trước, kèm thời gian mỗi mục đã chờ: yêu cầu của mọi phiên, của các máy tính khác khi chúng trực tuyến, và trên ứng dụng máy tính là thiết bị muốn ghép nối, những gì các máy tính khác yêu cầu máy này, một máy tính mà một trong số chúng giới thiệu và một cài đặt mà một máy đề xuất.',
          '**Cần sửa** liệt kê những gì đã ngừng hoạt động hoặc hoạt động kém đi, mỗi mục kèm cách sửa.',
          '**Chờ ở nơi phiên chạy** liệt kê những gì chỉ trả lời được ở nơi phiên đang chạy, và điều gì sẽ giúp bạn trả lời được ngay tại đây.',
          'Con số trên **Hộp thư** đếm những gì bạn trả lời được từ đây; một chấm cho biết có việc đang chờ được sửa.',
          'Khi có nhiều tài khoản Claude, bộ lọc **Tài khoản** hiện từng tài khoản một; khi đã ghép nối máy tính khác, bộ lọc **Máy tính** hiện từng máy một.',
          'Trên điện thoại, những gì chỉ ứng dụng máy tính trả lời hay sửa được sẽ ghi rõ như vậy, và không được tính vào con số.',
        ],
        tips: [
          'Trên bàn phím, J và K (hoặc ↓ và ↑) chuyển giữa các yêu cầu, Enter mở phiên của yêu cầu; A cho phép, Shift+A mở **Cho phép và ghi nhớ…**, D từ chối, F thêm phản hồi.',
          '**Đóng thông báo** cất một lỗi đi trên thiết bị này; các lỗi tự rời đi sau một ngày.',
        ],
        links: [{ label: 'Mở trang Hộp thư', path: '/inbox' }],
      },
      {
        heading: 'Những gì đang chờ ngoài các yêu cầu',
        terms: [
          {
            term: 'Thiết bị muốn ghép nối',
            text: 'Trên ứng dụng máy tính, nhấn **Cho phép…** rồi gõ con số mà thiết bị hiện, hoặc nhấn **Từ chối**. Hộp thoại đó cũng tự mở ra.',
          },
          {
            term: 'Các máy tính khác yêu cầu',
            text: 'Một cách sửa, một lần đăng nhập, một lần sao chép kho mã hay việc giữ một dự án đồng bộ mà máy tính khác yêu cầu máy này. Không có gì chạy cho đến khi có người ở đây xác nhận.',
          },
          {
            term: 'Một lời giới thiệu',
            text: 'Một máy tính của bạn giới thiệu một máy khác mà nó đã ghép nối: **Ghép nối với …** ghép nối máy này với máy đó, sau khi cả hai hiện cùng sáu chữ số; **Để sau** để từ chối. Trong lúc hai máy ghép nối, **Hiện việc ghép nối** mở lại phần ghép nối.',
          },
          {
            term: 'Một cài đặt được đề xuất',
            text: 'Một máy tính khác dùng máy chủ chuyển tiếp khác, hoặc chuyển mã nguồn theo cách khác: **Dùng cả ở đây** nhận cài đặt của máy đó, **Giữ cài đặt của máy này** giữ cài đặt của bạn.',
          },
          {
            term: 'Một mục kiểm tra bắt buộc lỗi',
            text: 'Trên máy này, chạy cách sửa ngay tại đây; trên máy khác, **Nhờ … sửa** sẽ hiện cách sửa cho người đang ở máy đó.',
          },
          {
            term: 'Cần cập nhật',
            text: 'Hai máy tính chạy phiên bản khác nhau: hãy cập nhật máy cũ hơn, hoặc nhờ máy đó cập nhật.',
          },
          {
            term: 'Đã thay đổi trên cả hai máy tính',
            text: 'Đồng bộ mã của dự án đó đang tạm dừng: **Chọn…** mở **Máy tính › Đồng bộ mã nguồn**, nơi bạn giữ một bên.',
          },
          {
            term: 'Một bản sao đang tạm dừng',
            text: 'Một bản sao giữ trên máy tính khác đang chờ một điều chỉ bạn thay đổi được ở đó, chẳng hạn quyền **Di chuyển** của nó.',
          },
          {
            term: 'Sao lưu, di chuyển hay xóa thất bại',
            text: 'Trong ngày qua: **Thử lại** chạy lại một lần sao lưu; **Chi tiết** mở đúng loại thay đổi đó trên **Tài khoản › Thay đổi gần đây**.',
          },
          {
            term: 'Chưa bị thu hồi ở mọi nơi',
            text: 'Một máy tính bạn đã thu hồi ở mọi nơi mà vài máy của bạn, chẳng hạn một máy đang ngoại tuyến, vẫn chưa được báo: mỗi máy sẽ thu hồi nó khi kết nối lần tới, và đến lúc đó vẫn cho nó vào. **Đóng thông báo** cất mục này đi.',
          },
          {
            term: 'Một lần đăng nhập',
            text: 'Một tài khoản đã đăng xuất, bị từ chối, chưa có token ở đây, hoặc đăng nhập bằng một tài khoản Claude khác: **Đăng nhập…**, hoặc **Giữ lại**.',
          },
          {
            term: 'Bản cập nhật hay một quyền',
            text: 'Trên ứng dụng máy tính: **Cài bản cập nhật…** mở **Cài đặt › Cập nhật phần mềm**; một quyền macOS còn thiếu sẽ mở System Settings.',
          },
        ],
      },
      {
        heading: 'Trả lời yêu cầu cấp quyền',
        intro: 'Đọc xem Claude muốn chạy hay thay đổi gì, rồi chọn:',
        terms: [
          { term: 'Cho phép một lần', text: 'Chỉ cho lần gọi này chạy.' },
          {
            term: 'Cho phép và ghi nhớ…',
            text: 'Cho phép ngay và ghi nhớ câu trả lời của bạn: trong phiên này, trong dự án của phiên hay ở mọi nơi, hoặc chỉ cho những gì khớp với các mẫu bạn viết. Những yêu cầu giống vậy sẽ thôi hỏi.',
          },
          {
            term: 'Luôn cho phép…',
            text: 'Hiện thay thế khi Mother Claude không ghi nhớ được yêu cầu: cho phép ngay và lưu quy tắc riêng của Claude Code, cho **Chỉ phiên này** hoặc vào một tệp cài đặt cho dự án hay cho riêng bạn.',
          },
          { term: 'Từ chối', text: 'Không cho chạy.' },
          {
            term: 'Từ chối kèm phản hồi…',
            text: 'Không cho chạy và nói với Claude nên làm gì thay vào đó. Đánh dấu **Dừng luôn lượt hiện tại** để dừng cả lượt.',
          },
        ],
        notes: [
          'Ghi nhớ câu trả lời cho một dự án hay mọi nơi, và lưu quy tắc vào tệp cài đặt, cần ứng dụng máy tính hoặc một thiết bị được phép thực hiện thao tác nguy hiểm. Thiết bị nào cũng ghi nhớ được cho phiên này.',
        ],
        links: [{ label: 'Xem “Quyền”', path: '/help/permissions' }],
      },
      {
        heading: 'Trả lời câu hỏi',
        steps: [
          'Chọn một câu trả lời cho mỗi câu hỏi, hoặc tự gõ câu trả lời của bạn.',
          'Nhấn **Gửi câu trả lời** (**Gửi các câu trả lời** nếu có nhiều câu hỏi).',
        ],
        points: ['**Bỏ qua** để không trả lời.'],
      },
      {
        heading: 'Xem xét kế hoạch',
        steps: [
          'Nhấn **Đọc toàn bộ kế hoạch**.',
          'Nhấn **Duyệt & tự chấp nhận sửa đổi** hoặc **Duyệt & xem từng sửa đổi**.',
        ],
        points: [
          '**Tiếp tục lập kế hoạch…** yêu cầu sửa kế hoạch thay vì cho phép: viết những gì cần đổi rồi nhấn **Gửi góp ý**.',
        ],
      },
      {
        heading: 'Yêu cầu nguy hiểm',
        intro:
          'Mother Claude đánh dấu một số yêu cầu là **nguy hiểm**: ví dụ ghi vào cài đặt của Claude Code, `.mcp.json`, tệp khởi động shell hay git hook. Thẻ sẽ nói rõ lý do.',
        points: [
          'Ứng dụng máy tính có thể cho phép các yêu cầu này.',
          'Điện thoại cần **Cho phép thao tác nguy hiểm** cho mạng mà nó đang dùng, bật trong ứng dụng máy tính tại **Điện thoại & thiết bị**.',
          'Thiết bị nào cũng có thể từ chối chúng.',
          'Chúng không bao giờ được ghi nhớ: thẻ của chúng chỉ có **Cho phép một lần**, nên lần nào cũng hỏi. Trong một phiên ở chế độ **Bỏ qua quyền**, bạn có thể chọn không bao giờ bị hỏi (xem **Quyền**).',
        ],
      },
      {
        heading: 'Phiên bắt đầu ở nơi khác',
        points: [
          'Khi đã cài plugin Mother Claude (**Phiên bắt đầu ở nơi khác**), yêu cầu cấp quyền từ một phiên terminal hay VS Code sẽ hiện ở đây, trong khi phiên đó vẫn hiện hộp thoại của riêng nó. Ai trả lời trước thì câu trả lời đó có hiệu lực; hộp thoại còn lại sẽ biến mất.',
          'Nếu chưa cài, các yêu cầu đó hiện trong **Chờ ở nơi phiên chạy**, và khi không có gì đang chờ, **Hộp thư** sẽ cho biết nơi cài plugin.',
          'Phiên ở chế độ **Bỏ qua quyền** gần như không hỏi gì, nên rất ít yêu cầu đến được với bạn.',
        ],
        links: [{ label: 'Xem “Phiên bắt đầu ở nơi khác”', path: '/help/foreign-sessions' }],
      },
      {
        heading: 'Nhận thông báo khi bạn đi vắng',
        points: [
          'Thông báo đẩy báo cho điện thoại của bạn về yêu cầu, câu hỏi, kế hoạch và các lượt đã xong, kể cả khi ứng dụng đang đóng.',
          'Yêu cầu từ tiện ích trình duyệt và HTTP API cũng hiện ở đây, dưới dạng các thẻ giống vậy.',
        ],
        links: [
          {
            label: 'Xem “Dùng trên điện thoại”',
            path: '/help/phone',
            fragment: 'push-notifications',
          },
        ],
      },
    ],
  },
  {
    id: 'permissions',
    title: 'Quyền',
    icon: 'shield',
    group: 'sessions',
    summary:
      'Cho Claude làm những gì bạn tin tưởng mà không phải hỏi mỗi lần, và thay đổi bất cứ lúc nào.',
    intro:
      'Một quyền là một câu trả lời Mother Claude ghi nhớ giúp bạn. Khi Claude xin chạy một lệnh hay sửa một tệp, hãy chọn **Cho phép và ghi nhớ…** thay vì **Cho phép một lần**: từ đó những yêu cầu giống vậy được cho phép, trong phạm vi bạn đã chọn. Mọi thứ khác, và mọi thao tác nguy hiểm, vẫn hỏi.',
    keywords: [
      'quyền',
      'ghi nhớ',
      'luôn cho phép',
      'mẫu',
      'quy tắc',
      'hỏi mọi thứ',
      'tạm dừng',
      'thôi hỏi',
    ],
    sections: [
      {
        heading: 'Ghi nhớ một câu trả lời',
        steps: [
          'Trên một yêu cầu, nhấn **Cho phép và ghi nhớ…**.',
          'Chọn phạm vi: **Trong phiên này**, **Trong … (mọi phiên)** cho dự án của phiên, hoặc **Mọi nơi trên máy Mac này** (**Mọi nơi trên máy PC này**).',
        ],
        points: [
          'Yêu cầu chạy ngay, và những yêu cầu giống vậy thôi hỏi ở nơi bạn đã chọn. Mỗi lựa chọn nói rõ nó bao gồm những gì, chẳng hạn “Mọi lệnh Bash, trong mọi phiên của shop.”',
          'Một lệnh cho máy tính khác của bạn có **Các lệnh từ phiên này**, **Các lệnh từ …** và **Mọi lệnh trên …**; một tác vụ giao cho máy đó có **Các tác vụ từ …** theo cách tương tự.',
          'Yêu cầu được một quyền cho phép sẽ không hiện thẻ: dòng thời gian của phiên ghi **Allowed by your permission** (đã cho phép theo quyền của bạn) cùng tên quyền đó.',
        ],
      },
      {
        heading: 'Chỉ cho phép một phần',
        intro:
          'Một lựa chọn không có mẫu cho phép mọi lần dùng công cụ đó ở đó: mọi lệnh Bash, mọi thay đổi tệp. Để cho phép ít hơn, nhấn **Chỉ khi khớp…**. Các dòng bắt đầu từ những gì Claude đã xin.',
        terms: [
          {
            term: 'Lệnh',
            text: 'Những từ mà lệnh bắt đầu bằng: `cargo test` bao gồm `cargo test --lib`, nhưng không bao giờ bao gồm `cargo test-foo`. Lệnh nối chuỗi hoặc chuyển hướng (`;`, `&&`, `|`, `>`, `$(`) luôn hỏi.',
          },
          {
            term: 'Tệp',
            text: 'Đường dẫn trong dự án: `src/**` là mọi thứ trong `src`, `*.md` là mọi tệp Markdown.',
          },
          {
            term: 'Trang web',
            text: 'Một trang web, hoặc mọi trang web thuộc một tên miền: `docs.rs`, `*.github.com`.',
          },
        ],
        steps: [
          'Sửa các dòng: **Thêm một mẫu** thêm một dòng (tối đa 20), × gỡ một dòng.',
          'Trong **Áp dụng ở đâu**, chọn phiên, dự án hoặc mọi nơi.',
          'Nhấn **Cho phép và ghi nhớ**.',
        ],
      },
      {
        heading: 'Ai được ghi nhớ những gì',
        points: [
          'Ai trả lời được một yêu cầu thì cũng ghi nhớ được nó **Trong phiên này**.',
          'Một dự án, hoặc mọi nơi, cần ứng dụng máy tính hoặc một điện thoại được phép thực hiện thao tác nguy hiểm (**Điện thoại & thiết bị**). Ở nơi khác, các lựa chọn đó bị làm mờ và cho biết nên trả lời ở đâu.',
          'Thao tác nguy hiểm luôn hỏi: thẻ của chúng ghi **Không thể ghi nhớ** và chỉ có **Cho phép một lần**. Có hai ngoại lệ, đều cần ứng dụng máy tính hoặc thiết bị được phép thực hiện thao tác nguy hiểm: tin nhắn cho một phiên chạy không hỏi quyền, khi đó quyền ghi rõ điều này (**Cả phiên không hỏi quyền**), và những gì Claude Code vẫn hỏi ở chế độ **Bỏ qua quyền** (bên dưới).',
        ],
      },
      {
        heading: 'Không bao giờ bị hỏi ở chế độ Bỏ qua quyền',
        intro:
          'Ngay cả ở chế độ **Bỏ qua quyền**, Claude Code vẫn hỏi trước vài lệnh rủi ro, như lệnh xóa một thư mục mà nó không biết chắc là gì. Nếu bạn cũng không muốn bị hỏi về những lệnh đó, hãy chọn một lần. Mặc định là tắt, và cần ứng dụng máy tính hoặc thiết bị được phép thực hiện thao tác nguy hiểm.',
        terms: [
          {
            term: 'Một phiên hoặc một dự án',
            text: 'Trên một yêu cầu như vậy, nhấn **Cho phép và ghi nhớ…**, rồi **Không bao giờ hỏi phiên này** hoặc **Không bao giờ hỏi phiên nào của …**.',
          },
          {
            term: 'Một nhóm',
            text: 'Đánh dấu **Không bao giờ hỏi tôi, kể cả về thao tác nguy hiểm** khi bắt đầu nhóm, hoặc nhấn **Không bao giờ hỏi tôi…** trên trang của nhóm. **Không bao giờ hỏi nhóm này** trên yêu cầu của một vai trò cũng làm như vậy.',
          },
          {
            term: 'Máy tính này',
            text: 'Bật **Không bao giờ hỏi các phiên ở chế độ Bỏ qua quyền** trong **Cài đặt › Bỏ qua quyền**. Mỗi máy tính có lựa chọn riêng. Phiên trong terminal hoặc trình soạn thảo được áp dụng khi plugin của Mother Claude đã được cài (**Phiên bắt đầu ở nơi khác**).',
          },
        ],
        points: [
          'Các câu hỏi này là lớp kiểm tra an toàn cuối cùng của Claude Code: không có nó, một lệnh sai có thể xóa nhầm thư mục trước khi có ai nhìn thấy. Chỉ dùng ở nơi bạn chấp nhận mất công việc.',
          'Một số việc vẫn hỏi, và thẻ nói rõ lý do: những gì chạm đến dữ liệu riêng của Mother Claude, những gì một quy tắc trong cài đặt của Claude Code hoặc một hook yêu cầu hỏi, và mọi thứ khi **Hỏi mọi thứ** đang bật.',
          'Câu hỏi, kế hoạch, đăng bài qua trình duyệt của bạn, và chạy việc gì đó trên máy tính khác vẫn hỏi như trước.',
          'Để được hỏi lại: **Gỡ bỏ** nó trong **Quyền**, hoặc nhấn **Hỏi tôi như trước** trên trang của nhóm. Những gì đã chạy mà không hỏi hiện trên trang của phiên là **Allowed without asking you** (đã cho phép mà không hỏi bạn).',
        ],
        links: [
          { label: 'Mở Cài đặt', path: '/settings', fragment: 'bypass-permissions' },
          { label: 'Mở trang Quyền', path: '/permissions' },
        ],
      },
      {
        heading: 'Thay đổi sau',
        steps: [
          'Mở **Quyền**: trên thanh bên của ứng dụng máy tính, hoặc trong **Thêm** trên điện thoại.',
          'Tìm quyền đó: các quyền được nhóm theo máy tính, rồi theo nơi chúng áp dụng.',
          'Nhấn **Sửa** để đổi mẫu hoặc nơi áp dụng, hoặc **Gỡ bỏ** để được hỏi lại.',
        ],
        points: [
          'Mỗi quyền cho biết nó cho phép gì, các mẫu của nó, đã được dùng bao nhiêu lần và lần cuối khi nào.',
          '**Hỏi mọi thứ** tạm dừng tất cả: Claude hỏi trước mọi việc, và các quyền của bạn được giữ cho đến khi bạn tắt nó.',
          'Cho phép nhiều hơn (thêm mẫu, mẫu rộng hơn, một dự án hay mọi nơi) cần cùng quyền như khi ghi nhớ ở đó.',
        ],
        links: [{ label: 'Mở trang Quyền', path: '/permissions' }],
      },
      {
        heading: 'Cài đặt riêng của Claude Code',
        points: [
          'Bên dưới các lựa chọn, **Hoặc lưu vào cài đặt riêng của Claude Code** liệt kê những gì chính Claude Code đề xuất, chẳng hạn một quy tắc trong `.claude/settings.local.json`. Các quy tắc đó nằm trong cài đặt của Claude Code, không nằm trong **Quyền**.',
          'Một yêu cầu Mother Claude không ghi nhớ được sẽ hiện **Luôn cho phép…** thay thế, khi Claude Code có đề xuất.',
        ],
      },
    ],
  },
  {
    id: 'new-session',
    title: 'Bắt đầu phiên mới',
    icon: 'plus',
    group: 'sessions',
    summary: 'Bắt đầu một phiên do Mother Claude chạy, điều khiển đầy đủ từ mọi thiết bị.',
    intro:
      'Phiên bắt đầu từ trang **Phiên mới** thuộc Mother Claude: yêu cầu duyệt, câu hỏi, lệnh ngắt và đổi mô hình đều dùng được từ máy tính này và từ điện thoại của bạn.',
    keywords: ['bắt đầu', 'khởi chạy', 'tạo', 'tạo phiên', 'dự án', 'lời nhắc đầu tiên'],
    sections: [
      {
        heading: 'Bắt đầu một phiên',
        steps: [
          'Trên **Phiên**, nhấn **Phiên mới**.',
          'Chọn một dự án trong **Dự án**, hoặc gõ một đường dẫn vào **Hoặc bất kỳ thư mục nào trên máy tính này** (ứng dụng máy tính).',
          'Nếu có nhiều tài khoản Claude, kiểm tra **Chạy dưới tài khoản**.',
          'Trong **Tùy chọn**, chọn **Mô hình**, **Mức nỗ lực** và **Quyền**, hoặc để **Mặc định** để dùng cài đặt Claude của riêng bạn.',
          'Tùy chọn: viết **Lời nhắc đầu tiên**, và nhấn **Thêm ảnh** để đính kèm ảnh.',
          'Nhấn **Bắt đầu phiên**.',
        ],
        tips: [
          'Ảnh có thể là PNG, JPEG, GIF hoặc WebP: tối đa 10 ảnh, mỗi ảnh 5 MB.',
          '**Mô hình** liệt kê những gì Claude Code cung cấp cho tài khoản của bạn, mỗi mô hình theo id của nó (chẳng hạn `claude-opus-5-6`). Trong **Luôn là bản mới nhất**, một lựa chọn như **Opus mới nhất** về sau sẽ là bản Opus kế tiếp.',
          'Nếu máy tính này có ứng dụng ChatGPT, mục **Trợ lý** cho bạn chọn Claude hoặc ChatGPT.',
        ],
        links: [
          { label: 'Mở trang Phiên mới', path: '/new' },
          { label: 'Trò chuyện với ChatGPT', path: '/help/chatgpt' },
        ],
      },
      {
        heading: 'Phiên chạy bằng tài khoản nào',
        points: [
          'Khi có nhiều tài khoản, **Chạy dưới tài khoản** chọn sẵn tài khoản của dự án, hoặc tài khoản mặc định cho phiên mới.',
          'Tài khoản không chạy được ở đây (đã đăng xuất, hoặc chưa có token trên máy tính này) sẽ bị làm mờ.',
        ],
        links: [{ label: 'Xem “Tài khoản Claude”', path: '/help/accounts' }],
      },
      {
        heading: 'Từ điện thoại',
        points: [
          'Chọn một trong các dự án gần đây: gõ thư mục bất kỳ chỉ làm được trên ứng dụng máy tính.',
          'Phiên mới chỉ bắt đầu được trong thư mục mà Claude Code đã tin cậy trên máy tính của bạn (đã mở ở đó một lần). Nếu không, bạn sẽ thấy `untrusted_cwd`: hãy mở thư mục đó trong Claude Code trên máy tính một lần.',
          'Chỉ chọn được **Bỏ qua quyền** trong ứng dụng máy tính, hoặc trên thiết bị được phép thực hiện thao tác nguy hiểm.',
        ],
      },
    ],
  },
  {
    id: 'chatgpt',
    title: 'Trò chuyện với ChatGPT',
    icon: 'sparkle',
    group: 'sessions',
    summary:
      'Dùng ChatGPT trên máy tính này bên cạnh Claude: để viết nội dung, tạo hình ảnh hoặc hỏi thêm một ý kiến.',
    intro:
      'Khi ứng dụng ChatGPT đã được cài và đăng nhập, bạn có thể trò chuyện với ChatGPT ngay tại đây. Các cuộc trò chuyện nằm chung danh sách với phiên Claude, hỏi bạn bằng cùng loại thẻ và dùng được từ điện thoại. Chúng dùng gói ChatGPT của chính bạn, và những gì ChatGPT đọc sẽ được gửi tới OpenAI, giống như trong ứng dụng của nó.',
    keywords: ['hình ảnh', 'vẽ', 'viết', 'bài đăng', 'trợ lý'],
    sections: [
      {
        heading: 'Bật ChatGPT',
        steps: [
          'Cài ứng dụng ChatGPT từ chatgpt.com/download và đăng nhập. Trên Windows, hãy cài Codex, chương trình dòng lệnh của OpenAI, và đăng nhập vào đó.',
          'Trong ứng dụng máy tính, mở **Tài khoản** và nhấn **Dùng ChatGPT** ở mục **ChatGPT**.',
          'Nếu chưa ai đăng nhập, nhấn **Đăng nhập**: trang của chính ChatGPT sẽ mở trong trình duyệt.',
        ],
        points: [
          'Mother Claude dùng gói ChatGPT của bạn, không bao giờ dùng khóa API. **Tài khoản** › **Mức dùng** cho biết đã dùng bao nhiêu trong hạn mức 5 giờ và hằng tuần. Ứng dụng ChatGPT dùng chung gói này, và hình ảnh tốn nhiều hơn văn bản.',
          'Ở đây không có nút đăng xuất: làm vậy sẽ đăng xuất cả ứng dụng ChatGPT.',
        ],
        links: [{ label: 'Mở Tài khoản', path: '/accounts' }],
      },
      {
        heading: 'Bắt đầu một cuộc trò chuyện',
        intro:
          'Cách nhanh nhất: mở **ChatGPT** trong menu, viết điều bạn muốn rồi nhấn **Bắt đầu**. Để chọn nhiều hơn:',
        steps: [
          'Nhấn **Phiên mới** và chọn **ChatGPT** ở mục **Trợ lý**.',
          'Chọn một dự án, và ChatGPT làm việc trong thư mục đó. Với **Không thuộc dự án nào**, nó làm việc trong một thư mục riêng, **Mother Claude** trong thư mục nhà của bạn. Trang **Tài khoản** trong ứng dụng máy tính cho đổi thư mục này.',
          'Ở **Tùy chọn**, chọn **Mô hình**, **Mức nỗ lực** và **ChatGPT được làm gì**, hoặc để nguyên.',
          'Viết lời nhắc đầu tiên rồi nhấn **Bắt đầu phiên**.',
        ],
        tips: [
          'Tin nhắn bạn gửi khi ChatGPT đang làm sẽ được đưa vào chính câu trả lời đó. **Gửi ngay** dừng việc nó đang làm và bắt đầu với tin nhắn của bạn.',
          'Bạn có thể hẹn giờ gửi lời nhắc cho nó, giống như với phiên Claude.',
        ],
        links: [
          { label: 'Mở ChatGPT', path: '/chatgpt' },
          { label: 'Mở Phiên mới', path: '/new' },
        ],
      },
      {
        heading: 'Từ một máy tính không có ChatGPT',
        intro:
          'Khi một máy tính của bạn có ChatGPT còn máy kia thì không, máy kia cũng dùng được. Cả hai phải đang bật và đã ghép nối.',
        points: [
          'Mở **ChatGPT** trong menu, hoặc chọn **ChatGPT** trong **Phiên mới**: cuộc trò chuyện bắt đầu trên máy có ChatGPT. Trang cho biết đó là máy nào, và bạn điều khiển cuộc trò chuyện từ chỗ bạn đang ngồi.',
          'Một phiên Claude có thể hỏi nó và nhờ nó tạo hình ảnh, như trên máy có ChatGPT. Hình được lưu vào chính dự án của phiên đó, và thẻ cho biết ChatGPT của máy nào tạo hình.',
          'Việc này dùng gói ChatGPT đang đăng nhập trên máy đó. **Tài khoản** cho biết đó là máy nào và gói đã dùng bao nhiêu.',
          'Cần quyền **Điều khiển** mà máy đó cấp cho máy này trong **Máy tính**.',
          'ChatGPT của chính máy này được dùng trước khi nó sẵn sàng. Nếu không, máy có ChatGPT còn nhiều gói nhất sẽ được dùng; khi không máy nào dùng được, bạn sẽ thấy mỗi máy thiếu gì.',
        ],
        links: [
          { label: 'Mở Máy tính', path: '/computers' },
          { label: 'Mỗi máy tính được làm gì', path: '/help/machines-permissions' },
        ],
      },
      {
        heading: 'ChatGPT được làm gì',
        terms: [
          {
            term: 'Chỉ đọc',
            text: 'Nó đọc thư mục và không sửa gì. Muốn làm hơn, nó sẽ hỏi trước.',
          },
          {
            term: 'Làm việc trong thư mục này',
            text: 'Nó sửa tệp trong thư mục. Nó hỏi trước khi làm gì bên ngoài và trước khi dùng mạng.',
          },
          {
            term: 'Không giới hạn',
            text: 'Nó làm mọi thứ mà không hỏi. Chỉ ứng dụng máy tính, hoặc thiết bị được phép thực hiện thao tác nguy hiểm, mới chọn được.',
          },
        ],
        points: [
          'Nó hỏi bằng thẻ như Claude: kèm câu lệnh, hoặc kèm từng tệp với các thay đổi. **Cho phép và ghi nhớ…** cùng các quyền đã lưu của bạn hoạt động như nhau.',
          'Bạn đổi được bất cứ lúc nào ở phía trên ô nhập tin nhắn. Thay đổi có hiệu lực từ câu trả lời kế tiếp.',
          'Khả năng tự điều khiển trình duyệt và máy tính của chính ChatGPT luôn tắt trong các cuộc trò chuyện này. Để vào trang web, nó dùng trình duyệt của bạn qua tiện ích Mother Claude, theo cùng quy tắc như Claude.',
        ],
        links: [
          { label: 'Cách duyệt yêu cầu', path: '/help/approvals' },
          { label: 'Cách quyền hoạt động', path: '/help/permissions' },
        ],
      },
      {
        heading: 'Hình ảnh',
        points: [
          'Cứ mô tả hình ảnh bạn muốn bằng lời. Hình sẽ hiện trong cuộc trò chuyện; nhấn vào để xem ở kích thước đầy đủ.',
          '**Lưu vào dự án** đặt hình vào thư mục `pictures` của dự án. Không bao giờ ghi đè lên tệp có sẵn.',
          'Bạn cũng có thể gửi hình cho ChatGPT: đính kèm vào tin nhắn.',
        ],
      },
      {
        heading: 'Khi gói đã dùng hết',
        intro:
          'ChatGPT dừng lại cho đến khi khung 5 giờ hoặc khung tuần bắt đầu lại. Claude làm tiếp thay nó, để không việc gì bị bỏ dở.',
        points: [
          'Cuộc trò chuyện được làm tiếp trong một phiên Claude ở cùng thư mục, và phiên đó biết những gì đã nói. Cuộc trò chuyện cho biết nó đi tiếp ở đâu, kèm nút **Mở nó**; những gì bạn viết trong lúc này được chuyển đến đó. Cuộc trò chuyện bạn bắt đầu trong lúc này cũng vậy.',
          'Vai trò trong một nhóm được giao cho Claude cho đến khi dùng lại được. Khi đó, giữa hai tác vụ, vai trò trở về với ChatGPT, trong cuộc trò chuyện cũ. Ô của vai trò ghi rõ đến khi nào, và **Giữ Claude** để Claude giữ luôn.',
          'Claude làm tiếp bằng Opus mới nhất, nỗ lực **Tối đa** và **Bỏ qua quyền**. Bạn đổi điều này trong ứng dụng máy tính: **Tài khoản**, dưới **ChatGPT**. Ở đó bạn cũng tắt được, để mọi thứ chờ.',
          'Những gì do một phiên khác yêu cầu, hoặc do một thiết bị không được phép thực hiện thao tác nguy hiểm, Claude làm với **Chấp nhận chỉnh sửa**: Claude hỏi trước khi chạy lệnh. Khi Claude đã làm tiếp với **Bỏ qua quyền**, các phiên và thiết bị đó không viết cho nó được.',
          'Khi đó, những gì đã nói với ChatGPT được gửi cho Anthropic.',
          'Hình ảnh phải chờ: Claude không tạo được.',
          'Trong một dự án, Claude chỉ làm tiếp khi bạn đã từng dùng Claude Code ở thư mục đó. Nếu không, cuộc trò chuyện báo rõ như vậy: hãy hỏi lại khi dùng lại được.',
        ],
        links: [{ label: 'Mở Tài khoản', path: '/accounts' }],
      },
      {
        heading: 'Làm việc cùng các phiên Claude',
        intro:
          'Claude hiểu mã nguồn của bạn; ChatGPT viết và vẽ. Hai bên có thể hỏi nhau, và bạn quyết định những gì được chuyển từ bên này sang bên kia.',
        terms: [
          {
            term: 'Trong cuộc trò chuyện ChatGPT',
            text: '"Hỏi phiên shop-app xem phiên bản này có gì mới, rồi viết một bài đăng ngắn về nó, kèm một hình ảnh."',
          },
          {
            term: 'Trong một phiên Claude',
            text: '"Hỏi ChatGPT ba cái tên cho tính năng này", hoặc "Nhờ ChatGPT làm một banner từ logo.png, tỉ lệ 3:1, và lưu vào docs/img".',
          },
        ],
        points: [
          '**Cùng ChatGPT làm việc này…** trong menu **⋮** của một phiên bắt đầu một cuộc trò chuyện ChatGPT biết cần hỏi phiên nào.',
          'Lần đầu, một thẻ sẽ hỏi bạn. Thẻ ghi rõ lời của ai được gửi cho công ty nào: lời của Claude cho OpenAI, hoặc lời của ChatGPT cho Anthropic.',
          'Để không bị hỏi nữa, chọn **Cho phép và ghi nhớ…** trên thẻ, hoặc bật **Cả giữa Claude và ChatGPT** trong **Cài đặt › Các phiên làm việc cùng nhau**.',
          'ChatGPT hỏi trước khi xem bạn có những phiên nào. Nó nhận được tên và dự án của các phiên, không bao giờ nhận thư mục.',
          'Hình ảnh tạo cho một phiên Claude được lưu vào thư mục của phiên đó, trong `pictures` trừ khi bạn nói chỗ khác. Không bao giờ ghi đè lên tệp có sẵn.',
          'Khi hình phải có đúng một kích thước, ví dụ 1200 x 630 cho ảnh xem trước liên kết, hãy nói rõ. ChatGPT chỉ làm gần đúng, nên Mother Claude phóng to hoặc thu nhỏ tệp cho vừa và cắt đều phần thừa ở hai bên. Tệp vẫn ghi rõ là hình do AI tạo.',
          'ChatGPT không chạy lệnh trên các máy tính khác. Nó có thể chạy một vai trò trong một nhóm của bạn.',
        ],
        links: [{ label: 'Các phiên làm việc cùng nhau thế nào', path: '/help/sessions-together' }],
      },
      {
        heading: 'Dùng cùng ứng dụng ChatGPT',
        points: [
          'Cuộc trò chuyện bắt đầu ở đây cũng có trong ứng dụng ChatGPT. Nó vẫn ở đó khi bạn chọn **Bỏ khỏi danh sách này**.',
          'Để tiếp tục ở đây một cuộc trò chuyện từ ứng dụng: **Phiên mới**, **ChatGPT**, **Tiếp tục một cuộc trò chuyện từ ứng dụng ChatGPT…**.',
          'Mỗi lúc chỉ một trong hai bên viết được vào một cuộc trò chuyện. Mother Claude nhả ra 10 phút sau câu trả lời cuối, hoặc ngay lập tức khi bạn chọn **Đóng ở đây** trong menu.',
          'Nếu ứng dụng đang mở cuộc trò chuyện đó, **Tiếp tục trong một bản sao** sẽ tiếp tục ở đây, còn cuộc ban đầu giữ nguyên.',
        ],
      },
      {
        heading: 'Khác gì với phiên Claude',
        points: [
          'Không có lệnh gạch chéo, plugin, ultracode hay tạm dừng. **Ngắt** sẽ dừng nó.',
          'Nó ở lại máy tính nơi nó bắt đầu: Mother Claude không chuyển, không sao chép sang máy khác và không sao lưu nó.',
          'Không bao giờ truy cập được nó qua HTTP API.',
        ],
      },
    ],
  },
  {
    id: 'sessions-together',
    title: 'Các phiên làm việc cùng nhau',
    icon: 'sessions',
    group: 'sessions',
    summary:
      'Cho một phiên đọc, nhắn tin, hỏi hoặc khởi động các phiên khác của bạn, trên máy tính này hoặc các máy khác.',
    intro:
      'Nhờ các công cụ của Mother Claude, một phiên Claude Code hoặc một cuộc trò chuyện ChatGPT có thể làm việc với các phiên khác của bạn: tìm chúng, đọc những gì một phiên đã nói, gửi tin nhắn cho nó, hỏi nó và chờ câu trả lời, hoặc khởi động một phiên mới trong một dự án. Việc này dùng được cho các phiên trên máy tính này và trên các máy tính khác của bạn.',
    keywords: [
      'phiên khác',
      'nhắn tin giữa các phiên',
      'hỏi phiên khác',
      'đọc phiên khác',
      'chia sẻ dữ liệu',
      'cộng tác',
      'làm việc cùng nhau',
    ],
    sections: [
      {
        heading: 'Nhờ một phiên làm việc đó',
        steps: [
          'Trong một phiên, hãy yêu cầu bằng lời của bạn, ví dụ "Hỏi phiên f6a178a5 xem nó đã thiết lập phần lồng tiếng thế nào" hoặc "Khởi động một phiên trong multilingual-dubbed-video trên DESKTOP-PC và nhờ nó chạy các bài kiểm thử".',
          'Phiên đó dùng các công cụ: `session_list` tìm các phiên khác, `session_read` đọc một phiên, `session_send` gửi tin nhắn, `session_ask` hỏi và chờ câu trả lời, `session_start` khởi động một phiên mới.',
          'Trả lời thẻ hiện ra (xem bên dưới).',
        ],
        tips: [
          'Một phiên được gọi bằng id của nó, 8 ký tự đầu của id, hoặc đúng tên của nó.',
          'Các phiên có những công cụ này giống như có trình duyệt và bảng tác vụ: xem **Công cụ cho Claude Code**.',
        ],
        links: [{ label: 'Xem “Công cụ Claude Code”', path: '/help/claude-code-tools' }],
      },
      {
        heading: 'Phiên kia nhận được gì',
        points: [
          'Mỗi tin nhắn bắt đầu bằng một dòng cho biết nó đến từ phiên nào, dự án và máy tính của phiên đó, và cách trả lời.',
          '`session_ask` chờ đến khi lượt của phiên kia kết thúc và trả về câu trả lời của nó: 5 phút, trừ khi phiên hỏi muốn chờ lâu hơn, tối đa 30 phút. Nếu lúc đó phiên kia vẫn đang làm, `session_read` cho xem câu trả lời sau.',
          'Khi câu trả lời có thể đến lâu hơn, phiên có thể hỏi trong nền: nó làm việc tiếp hoặc kết thúc lượt, và câu trả lời tự đến với nó dưới dạng tin nhắn. Mother Claude chờ câu trả lời trong tối đa một ngày, kể cả sau khi khởi động lại. Một phiên đã kết thúc sẽ nhận câu trả lời khi bạn tiếp tục nó.',
          'Một phiên đã kết thúc sẽ được tiếp tục với tin nhắn, thành một phiên do Mother Claude chạy. Nếu một ứng dụng khác vẫn đang giữ nó, một bản sao sẽ tiếp tục thành phiên mới.',
          'Một phiên không bao giờ tự đọc, tự nhắn tin hay tự hỏi chính nó.',
        ],
      },
      {
        heading: 'Duyệt, hoặc cho phép từ nay về sau',
        points: [
          'Mỗi lần đọc, nhắn tin, hỏi hay khởi động đều hiện một thẻ trên phiên đang yêu cầu: phiên nào, ở đâu, và nội dung tin nhắn.',
          'Nhấn **Cho phép một lần**, hoặc **Cho phép và ghi nhớ…** rồi chọn **Chỉ với “…”** cho hai phiên này, theo cả hai chiều, **Từ phiên này**, **Từ …** cho dự án của nó, hoặc **Từ mọi phiên trên máy Mac này** (**Từ mọi phiên trên máy PC này**). Một dự án hay mọi phiên cần ứng dụng máy tính hoặc một thiết bị được phép thực hiện thao tác nguy hiểm.',
          'Để không bao giờ bị hỏi, hãy bật **Cho các phiên trao đổi với nhau mà không cần hỏi** trong **Cài đặt › Các phiên làm việc cùng nhau**. Nó vẫn bật cho đến khi bạn tắt ở đó.',
          'Tin nhắn cho một phiên chạy không có lời nhắc xin quyền (**Bỏ qua quyền**) được đánh dấu **nguy hiểm**: chỉ ứng dụng máy tính hoặc thiết bị được phép thực hiện thao tác nguy hiểm mới cho phép được. Ghi nhớ nó thì cũng bao gồm các phiên như vậy, và ghi rõ: **Cả phiên không hỏi quyền**. Trong Cài đặt, đó là **Cả các phiên chạy không hỏi quyền**.',
          'Giữa Claude và ChatGPT, thẻ còn ghi rõ lời của ai được gửi cho công ty nào. Chỉ quyền nào ghi rõ điều đó mới áp dụng: quyền lưu từ một thẻ như vậy, hoặc **Cả giữa Claude và ChatGPT** trong Cài đặt.',
          'Khi Claude Code hỏi trước liệu một phiên có được dùng các công cụ này không, cùng quyền đó cũng trả lời luôn: nhiều nhất một thẻ.',
          'Những gì bạn đã cho phép nằm trong **Quyền**, với tên **Trao đổi với các phiên khác**, và trong **Cài đặt › Các phiên làm việc cùng nhau**, nơi **Gỡ bỏ** rút lại từng quyền.',
        ],
        links: [
          { label: 'Mở trang Quyền', path: '/permissions' },
          { label: 'Mở Cài đặt', path: '/settings' },
        ],
      },
      {
        heading: 'Trên các máy tính khác của bạn',
        points: [
          'Một phiên tìm thấy các phiên mà máy tính khác của bạn cho hiện trên máy này, và bất kỳ phiên nào khác ở đó theo id của nó.',
          'Đọc cần quyền **Xem** mà máy tính đó cấp cho máy này; nhắn tin, hỏi và khởi động cần **Điều khiển**.',
          'Phiên mới ở đó chỉ khởi động được trong thư mục mà Claude Code đã từng dùng trên máy tính đó.',
        ],
        links: [{ label: 'Xem “Dùng phiên của máy khác”', path: '/help/machines-sessions' }],
      },
      {
        heading: 'Tin nhắn đến được những phiên nào',
        points: [
          'Các phiên do Mother Claude chạy, các cuộc trò chuyện ChatGPT, và các cuộc hội thoại của HTTP API: ngay lập tức.',
          'Các phiên bắt đầu trong terminal, VS Code hoặc JetBrains: qua plugin Mother Claude, ở bước tiếp theo của chúng, hoặc được gõ vào ô tmux của chúng.',
          'Mỗi lần đọc, nhắn tin, hỏi và khởi động đều được ghi vào nhật ký kiểm tra với các phiên và máy tính, không bao giờ kèm nội dung.',
        ],
      },
    ],
  },

  // ───────────────────────── Cài đặt và kết nối: điện thoại, nơi khác
  {
    id: 'phone',
    title: 'Dùng trên điện thoại',
    icon: 'phone',
    group: 'settings',
    summary:
      'Ghép nối điện thoại qua Wi-Fi, tin cậy chứng chỉ, thêm vào Màn hình chính, nhận thông báo đẩy.',
    intro:
      'Điện thoại của bạn mở cùng bảng điều khiển như ứng dụng máy tính, do máy tính của bạn cung cấp. Ghép nối một lần qua Wi-Fi ở nhà; để truy cập từ mọi nơi, xem phần Truy cập qua internet.',
    keywords: [
      'ghép nối',
      'mã qr',
      'mã ghép nối',
      'mạng nội bộ',
      'chứng chỉ',
      'thông báo',
      'thông báo đẩy',
      'màn hình chính',
      'di động',
      'thiết bị',
    ],
    sections: [
      {
        heading: 'Ghép nối điện thoại trên cùng Wi-Fi',
        steps: [
          'Trong ứng dụng máy tính, mở **Điện thoại & thiết bị**.',
          'Trong **Ghép nối điện thoại**, chọn **Cùng Wi-Fi**.',
          'Nhấn **Hiện mã ghép nối**. Một mã QR và một mã 12 ký tự sẽ hiện ra.',
          'Quét mã QR bằng camera của điện thoại.',
          'Điện thoại mở ra các phiên của bạn, đã ghép nối xong.',
        ],
        tips: [
          'Không quét được? Trên điện thoại, mở địa chỉ hiện bên dưới mã, gõ mã vào trang **Ghép nối thiết bị này**, rồi nhấn **Ghép nối**.',
          'Mỗi mã chỉ dùng được một lần và hết hạn sau 5 phút. Nếu máy tính có nhiều địa chỉ mạng, hãy chọn địa chỉ mà điện thoại kết nối được trong **Địa chỉ**.',
        ],
        notes: [
          'Mã **Cùng Wi-Fi** chỉ dùng được trong mạng của chính bạn. Chỉ ghép nối trên mạng mà bạn kiểm soát.',
        ],
        links: [{ label: 'Mở Điện thoại & thiết bị', path: '/devices' }],
      },
      {
        heading: 'Tin cậy chứng chỉ của máy tính',
        intro:
          'Ở nhà, điện thoại kết nối qua HTTPS bằng một chứng chỉ do máy tính của bạn tạo ra, nên trình duyệt sẽ cảnh báo một lần (“không riêng tư”). Tin cậy chứng chỉ này sẽ bật cập nhật trực tiếp trên iPhone, ứng dụng Màn hình chính và thông báo đẩy.',
        steps: [
          'Trên trang Ghép nối của điện thoại, mở **Tin cậy máy Mac này (khuyên dùng)**.',
          'iPhone hoặc iPad: chạm **Tải hồ sơ về**, rồi cài đặt hồ sơ trong Cài đặt › Cài đặt chung › VPN & Quản lý thiết bị (Settings › General › VPN & Device Management).',
          'iPhone hoặc iPad: trong Cài đặt › Cài đặt chung › Giới thiệu › Cài đặt tin cậy chứng nhận (Settings › General › About › Certificate Trust Settings), bật tin cậy hoàn toàn cho “Mother Claude”.',
          'Android: chạm **Tải chứng chỉ của máy Mac về** và cài đặt nó trong Cài đặt › Bảo mật › Cài đặt chứng chỉ › Chứng chỉ CA (Settings › Security › Install a certificate › CA certificate).',
          'Tải lại trang.',
        ],
        points: [
          '**Điện thoại & thiết bị** trên ứng dụng máy tính hiện dấu vân tay của chứng chỉ, để bạn so sánh với dấu vân tay mà điện thoại hiện.',
          'Chứng chỉ này chỉ bảo chứng được cho các địa chỉ riêng, nên không thể dùng nó để giả mạo một trang web công khai.',
        ],
      },
      {
        heading: 'Thêm vào Màn hình chính của iPhone',
        intro:
          'Ứng dụng thêm vào Màn hình chính giữ dữ liệu riêng, tách biệt với Safari, nên nó được ghép nối riêng.',
        steps: [
          'Trong Safari, chạm Chia sẻ › Thêm vào MH chính (Share › Add to Home Screen).',
          'Trong một thẻ Safari đã ghép nối, mở **Thêm › Cài đặt** và nhấn **Thiết lập ứng dụng trên Màn hình chính**.',
          'Mở ứng dụng từ Màn hình chính.',
          'Gõ mã vào trang Ghép nối của ứng dụng và nhấn **Ghép nối**.',
        ],
        tips: [
          'Mã chỉ dùng được một lần, trong 5 phút, và chỉ cho thiết bị này. Cùng mã đó cũng ghép nối được điện thoại này ở một địa chỉ khác, chẳng hạn địa chỉ đường hầm của bạn.',
        ],
      },
      {
        heading: 'Thông báo đẩy',
        intro:
          'Thông báo đẩy đến được điện thoại ngay cả khi ứng dụng đang đóng. Nó cần một địa chỉ HTTPS đáng tin cậy: địa chỉ đường hầm của bạn, hoặc địa chỉ ở nhà sau khi đã tin cậy chứng chỉ. Trên iPhone, nó chỉ hoạt động trong ứng dụng Màn hình chính.',
        steps: [
          'Trên điện thoại, mở **Thêm › Cài đặt**.',
          'Trong **Thông báo**, nhấn **Bật** cạnh **Thông báo đẩy**.',
          'Cho phép thông báo khi trình duyệt hỏi.',
          'Chọn các sự kiện bạn muốn: **Yêu cầu cấp quyền**, **Câu hỏi**, **Kế hoạch**, **Hoàn tất**, **Lỗi**, **Khi Claude yêu cầu** và **Đang chờ bạn**.',
          'Nhấn **Gửi thử**.',
        ],
        points: [
          '**Hiện chi tiết** thêm lệnh hoặc câu hỏi vào thông báo.',
          'Cho riêng một phiên: mở menu **⋮** của phiên và chọn **Theo dõi** hoặc **Tắt tiếng**, hoặc **Báo cho tôi khi lượt này xong**.',
          'Không có thông báo nào được đẩy tới thiết bị đang mở ứng dụng trước mặt bạn, và nhiều thông báo dồn dập từ một phiên sẽ được gộp lại.',
          'Ứng dụng máy tính không cần thông báo đẩy: nó hiện mọi thứ trực tiếp.',
        ],
        notes: ['Máy tính của bạn gửi mọi thông báo, nên máy phải đang thức và có mạng.'],
      },
      {
        heading: 'Điện thoại làm được gì',
        points: [
          'Các thẻ ở dưới cùng là **Phiên** (có các thẻ **Tác tử** và **Dự án**), **Hộp thư**, **Nhóm** (có **Mẫu quy trình** và **Công suất**) và **Thêm**: trong **Kết nối** là **Máy tính**, **Điện thoại & thiết bị**, **Trình duyệt** và **HTTP API**; trong **Quản lý** là **Tài khoản** (có **Mức dùng** và **Thay đổi gần đây**), **Bản sao lưu**, **Quyền** và **Cài đặt** (có **Công cụ cho Claude Code**); sau cùng là **Trợ giúp**.',
          'Xem mọi phiên, trả lời yêu cầu duyệt, câu hỏi và kế hoạch, gửi tin nhắn và ảnh, bắt đầu phiên và tiếp tục phiên.',
          'Việc ghép nối thiết bị, truy cập qua internet, quyền của từng thiết bị và cài plugin chỉ thay đổi được trong ứng dụng máy tính.',
          'Thao tác nguy hiểm cần được cấp quyền cho thiết bị này trong ứng dụng máy tính (**Điện thoại & thiết bị**, trong **Thiết bị đã ghép nối**).',
        ],
      },
      {
        heading: 'Điện thoại & thiết bị trên điện thoại',
        intro:
          'Trên điện thoại, **Điện thoại & thiết bị** hiện điện thoại này và mọi thiết bị đã ghép nối với máy tính của bạn, ở chế độ chỉ xem.',
        terms: [
          {
            term: 'Thiết bị này',
            text: '**Tên** của thiết bị, **Mạng** mà nó dùng để kết nối tới máy tính của bạn, và nó có được làm **Thao tác nguy hiểm** ở đó không.',
          },
          {
            term: 'Thiết bị đã ghép nối',
            text: 'Mọi thiết bị đã ghép nối, thiết bị này đứng đầu: đang trực tuyến hay lần hoạt động gần nhất, và các thao tác nguy hiểm mà nó được phép làm.',
          },
        ],
      },
      {
        heading: 'Hủy ghép nối điện thoại này',
        steps: [
          'Trên điện thoại, mở **Thêm › Cài đặt**.',
          'Trong **Kết nối**, nhấn **Hủy ghép nối thiết bị này**.',
          'Nhấn tiếp **Nhấn lần nữa để hủy ghép nối**.',
        ],
        points: [
          'Thông báo đẩy của điện thoại dừng lại và ứng dụng máy tính quên thiết bị này. Bạn cũng có thể thu hồi nó trên ứng dụng máy tính, trong **Điện thoại & thiết bị**.',
        ],
      },
    ],
  },
  {
    id: 'internet',
    title: 'Truy cập qua internet và thiết bị',
    icon: 'shield',
    group: 'settings',
    summary: 'Kết nối tới máy tính qua đường hầm, cho phép thiết bị, và quản lý quyền của chúng.',
    intro:
      'Khi không ở nhà, điện thoại kết nối tới máy tính của bạn qua một đường hầm do bạn chạy (Tailscale, ngrok hoặc Cloudflare). Mother Claude không bao giờ tự mở cổng ra internet, và truy cập qua internet tắt cho đến khi bạn bật nó.',
    keywords: ['đường hầm', 'từ xa', 'vắng nhà', 'thu hồi', 'cấp quyền', 'cổng', 'thiết bị'],
    sections: [
      {
        heading: 'Bật truy cập qua internet',
        where: 'desktop',
        steps: [
          'Mở **Điện thoại & thiết bị**.',
          'Trong **Truy cập Internet**, bật **Cho phép truy cập qua đường hầm**.',
          'Trong **Khởi chạy đường hầm**, sao chép lệnh cho loại đường hầm bạn dùng.',
          'Chạy lệnh đó trong terminal trên máy tính của bạn.',
          'Chờ địa chỉ hiện trong **Địa chỉ công khai**.',
        ],
        terms: [
          {
            term: 'Tailscale Serve',
            text: 'Khuyên dùng: chỉ các thiết bị đã đăng nhập vào tailnet của bạn mới kết nối được.',
          },
          { term: 'ngrok', text: 'Một địa chỉ ngẫu nhiên, hoặc tên miền cố định của bạn.' },
          {
            term: 'Cloudflare quick tunnel',
            text: 'Mỗi lần chạy có một địa chỉ mới, nên điện thoại phải ghép nối lại.',
          },
          { term: 'Tailscale Funnel', text: 'Công khai: ai cũng truy cập được địa chỉ này.' },
        ],
        tips: [
          'Mother Claude tự tìm địa chỉ của ngrok, Cloudflare quick tunnel và Tailscale. Với đường hầm khác, gõ địa chỉ `https://` của nó vào **Hoặc tự nhập**.',
        ],
        links: [{ label: 'Mở Điện thoại & thiết bị', path: '/devices' }],
      },
      {
        heading: 'Ghép nối điện thoại qua internet',
        where: 'desktop',
        steps: [
          'Trong **Ghép nối điện thoại**, chọn **Internet**.',
          'Nhấn **Hiện mã ghép nối**.',
          'Quét mã bằng điện thoại (ví dụ khi đang dùng dữ liệu di động). Điện thoại sẽ hiện 4 chữ số.',
          'Trong ứng dụng máy tính, hộp thoại **Cho phép thiết bị mới?** tự mở ra; hoặc nhấn **Cho phép…** trên thẻ của nó trong **Hộp thư**.',
          'Gõ 4 chữ số mà điện thoại hiện vào **Số hiển thị trên thiết bị**, rồi nhấn **Cho phép**.',
        ],
        points: [
          'Không ai vào được qua internet nếu bạn không gõ các chữ số đó trên máy tính của mình. Nhập sai ba lần thì yêu cầu bị từ chối.',
          'Điện thoại đã ghép nối ở nhà sẽ chưa được ghép nối ở địa chỉ đường hầm, vì trình duyệt lưu dữ liệu riêng cho từng địa chỉ. Ở nơi điện thoại đã ghép nối, nhấn **Cài đặt › Thiết lập ứng dụng trên Màn hình chính** để lấy mã, rồi gõ mã đó vào trang Ghép nối ở địa chỉ mới.',
        ],
      },
      {
        heading: 'Địa chỉ Tailscale',
        points: [
          '**Lắng nghe cả trên Tailscale** đưa bảng điều khiển lên cả địa chỉ Tailscale của máy tính bạn (100.x.y.z).',
          'Yêu cầu đến địa chỉ đó được tính là từ internet: mã **Cùng Wi-Fi** bị từ chối, và quyền dành cho internet được áp dụng.',
        ],
      },
      {
        heading: 'Tắt truy cập qua internet',
        steps: ['Trong **Truy cập Internet**, tắt **Cho phép truy cập qua đường hầm**.'],
        points: [
          'Thao tác này đóng cổng đường hầm và cắt mọi kết nối đã đi qua nó.',
          'Hãy trỏ đường hầm vào cổng 6726, như các lệnh trong **Khởi chạy đường hầm**. Một đường hầm trỏ vào cổng 6725 sẽ vẫn hoạt động sau khi bạn tắt mục này.',
        ],
      },
      {
        heading: 'Quản lý thiết bị đã ghép nối',
        where: 'desktop',
        intro:
          '**Thiết bị đã ghép nối**, trên **Điện thoại & thiết bị**, liệt kê mọi thiết bị cùng nền tảng của nó, lần kết nối gần nhất (khi nào, bằng cách nào) và các kết nối đang mở.',
        terms: [
          { term: 'Biểu tượng bút chì', text: 'Đổi tên thiết bị.' },
          {
            term: 'Thu hồi',
            text: 'Nhấn hai lần (**Nhấn lần nữa để thu hồi**). Thiết bị bị ngắt kết nối ngay và phải ghép nối lại.',
          },
          {
            term: 'Cho phép thao tác nguy hiểm (LAN)',
            text: 'Cho thiết bị làm những việc vốn chỉ dành cho ứng dụng máy tính, khi nó đang ở trong mạng nhà bạn.',
          },
          {
            term: '… qua internet',
            text: 'Tương tự, nhưng qua đường hầm hoặc địa chỉ Tailscale. Hãy để tắt trừ khi bạn thật sự cần: khi bật, một chiếc điện thoại bị đánh cắp có thể chạy bất cứ thứ gì trên máy tính của bạn.',
          },
        ],
        points: [
          'Thao tác nguy hiểm gồm: chế độ bỏ qua quyền, lưu quy tắc vào cài đặt, gỡ bỏ phiên, gửi phím thô vào terminal, và cho phép các lệnh bị đánh dấu nguy hiểm. Mặc định, chúng bị tắt với mọi thiết bị.',
          'Thiết bị không dùng trong 30 ngày sẽ tự động bị hủy ghép nối.',
          'Mỗi thiết bị mới, và mỗi thao tác nguy hiểm mà một thiết bị thực hiện, đều hiện thông báo trong ứng dụng máy tính.',
        ],
      },
      {
        heading: 'Cảnh báo ở mục Truy cập Internet',
        terms: [
          {
            term: 'Trình kiểm tra của ngrok đang ghi lại',
            text: 'Khởi động lại ngrok với `--inspect=false`, như lệnh ngrok trong **Khởi chạy đường hầm**.',
          },
          {
            term: 'Địa chỉ của quick tunnel thay đổi',
            text: 'Điện thoại phải ghép nối lại và thông báo đẩy ngừng hoạt động. Hãy dùng Tailscale, tên miền cố định của ngrok hoặc một đường hầm Cloudflare có tên.',
          },
          {
            term: 'Tailscale Funnel là công khai',
            text: 'Với thiết bị của riêng bạn, hãy dùng Serve.',
          },
          {
            term: 'Một đường hầm trỏ vào cổng API',
            text: 'Ai tìm ra địa chỉ đó cũng có thể thử điều khiển Claude, nên chế độ không cần token của API bị tắt cho đến khi đường hầm đó dừng.',
          },
          { term: 'Đường hầm TCP thô', text: 'Hãy dùng đường hầm HTTP thay thế.' },
        ],
      },
    ],
  },
  {
    id: 'foreign-sessions',
    title: 'Phiên bắt đầu ở nơi khác',
    icon: 'plug',
    group: 'settings',
    summary:
      'Trả lời và nhắn tin cho phiên terminal, VS Code và JetBrains bằng plugin, hoặc qua tmux.',
    intro:
      'Mother Claude hiện mọi phiên Claude Code trên máy tính của bạn, bất kể thứ gì đã bắt đầu chúng, và bạn có thể xem chúng ngay. Để trả lời và nhắn tin cho các phiên bạn bắt đầu trong terminal, VS Code, JetBrains hay Claude Desktop, hãy cài plugin Mother Claude trong **Phiên bắt đầu ở nơi khác**.',
    keywords: [
      'phiên bên ngoài',
      'điều khiển phiên bên ngoài',
      'dòng lệnh',
      'tải lại plugin',
      'tác vụ nền',
      'gỡ cài đặt',
      'cài plugin',
    ],
    sections: [
      {
        heading: 'Cài plugin Mother Claude',
        where: 'desktop',
        steps: [
          'Mở **Phiên bắt đầu ở nơi khác**.',
          'Ở dòng của tài khoản Claude của bạn, nhấn **Cài đặt** (tài khoản token dùng dòng đầu tiên, của tài khoản Mặc định).',
          'Chờ đến khi cột **Plugin** ghi **Bật**.',
          'Trong mỗi phiên đã chạy từ trước, gõ `/reload-plugins` (hoặc khởi động lại phiên).',
        ],
        points: [
          'Thao tác này cài plugin Mother Claude bằng chính lệnh `claude plugin install` của Claude Code. `settings.json` và các hook riêng của bạn không bao giờ bị động đến.',
          'Phiên mới tự báo cáo về: **Phiên đang gửi báo cáo** đếm các phiên đó. Bên dưới bảng, một dòng đếm các phiên đang chạy đã bắt đầu trước khi cài, vẫn cần `/reload-plugins`.',
          'Khi Mother Claude đóng, các phiên của bạn hoạt động y như trước.',
        ],
        tips: [
          'Từ một phiên bạn chỉ xem được, **Thiết lập Phiên bắt đầu ở nơi khác** (bên dưới ô nhập tin nhắn, hoặc cạnh những gì không dùng được và lý do) sẽ mở cùng trang đó. Trên điện thoại, chỗ đó cho biết cần nhấn gì trên máy tính của bạn.',
        ],
        notes: [
          '**Cài đặt** bị làm mờ khi không tìm thấy lệnh `claude` của Claude Code. Hãy cài Claude Code, hoặc mở ứng dụng từ một shell mà lệnh `claude` chạy được.',
        ],
        links: [{ label: 'Mở Phiên bắt đầu ở nơi khác', path: '/elsewhere' }],
      },
      {
        heading: 'Một bảng cho mọi tài khoản',
        intro:
          'Mỗi tài khoản Claude có thư mục riêng thì có bản plugin riêng, nên **Phiên bắt đầu ở nơi khác** có một dòng cho mỗi tài khoản: tài khoản Mặc định trước, rồi đến từng tài khoản thư mục. Tài khoản token dùng thư mục của tài khoản Mặc định, và cả dòng của nó.',
        terms: [
          {
            term: 'Tài khoản Claude',
            text: 'Tài khoản đó, và thư mục mà plugin được cài vào.',
          },
          {
            term: 'Plugin',
            text: '**Bật**, **Đã cài, đang tắt** (có cài nhưng không làm gì) hoặc **Chưa cài**, kèm phiên bản của nó.',
          },
          {
            term: 'Phiên đang gửi báo cáo',
            text: 'Các phiên đang chạy có plugin đang báo cáo về Mother Claude.',
          },
          { term: 'Sự kiện hook gần nhất', text: 'Thời điểm plugin báo cáo lần gần nhất.' },
        ],
        points: [
          'Trong ứng dụng máy tính, dòng **Phiên bắt đầu ở nơi khác** của mỗi tài khoản trên trang **Tài khoản** cũng dẫn tới đó.',
          'Trên điện thoại, bảng chỉ để xem: việc cài và gỡ cài đặt làm trong ứng dụng máy tính.',
        ],
      },
      {
        heading: 'Những gì làm được qua plugin',
        points: [
          'Cho phép yêu cầu cấp quyền, trả lời câu hỏi và kế hoạch. Hộp thoại riêng của phiên vẫn còn: ai trả lời trước thì câu trả lời đó có hiệu lực.',
          'Gửi tin nhắn. Tin nhắn đến khi Claude gọi công cụ kế tiếp hoặc khi hết lượt, và phiên đang rảnh sẽ được đánh thức để đọc. Tin nhắn đến được Claude nhưng không hiện trong cửa sổ riêng của phiên; chỉ câu trả lời của Claude hiện ở đó.',
          'Ngắt. Lệnh ngắt có hiệu lực ở lần gọi công cụ kế tiếp.',
          'Không đổi được mô hình, mức nỗ lực hay dùng lệnh gạch chéo theo cách này, còn chế độ quyền chỉ đổi được cùng với một lần cho phép (ví dụ một kế hoạch). **Tiếp tục ở đây** cho bạn tất cả những thứ đó.',
        ],
      },
      {
        heading: 'Phiên trong tmux',
        points: [
          'Mother Claude gõ vào khung tmux của phiên, nên tin nhắn, lệnh gạch chéo và phím Esc hoạt động như thể bạn tự gõ.',
          'Nó không gõ khi đang có hộp thoại mở, nên không bao giờ vô tình trả lời hộp thoại đó. Hãy trả lời hộp thoại, hoặc mở **Xem terminal**.',
          'Nếu chưa có plugin, yêu cầu duyệt ở đó được trả lời bằng phím, trong **Xem terminal** ở menu của phiên.',
          '`/compact`, `/clear`, `/context`, `/usage`, `/cost`, `/status`, `/todos`, `/model`, `/effort`, `/rename` và `/btw` dùng được từ mọi thiết bị. Các lệnh khác, phím và dấu `!` ở đầu cần một thiết bị được phép thực hiện thao tác nguy hiểm.',
        ],
      },
      {
        heading: 'Tác vụ nền',
        points: [
          'Tác vụ bắt đầu bằng `claude --bg` có thể được dừng, khởi động lại và gỡ bỏ từ menu **⋮** của nó, trong nhóm **Tiến trình của phiên**.',
          '**Xem terminal** hiện những gì tác vụ in ra.',
          'Gõ vào một tác vụ vẫn là tính năng thử nghiệm và cần một thiết bị được phép thực hiện thao tác nguy hiểm.',
        ],
      },
      {
        heading: 'Tiếp quản một phiên',
        intro: 'Để điều khiển hoàn toàn bất kỳ phiên nào, hãy dùng **Tiếp tục ở đây**.',
        points: [
          'Phiên vẫn đang chạy ở nơi khác sẽ tiếp tục ở đây thành phiên mới, một bản sao do bạn điều khiển; bản gốc vẫn tiếp tục chạy.',
          'Phiên đã kết thúc sẽ tiếp tục ngay tại chỗ.',
        ],
        links: [
          { label: 'Xem “Tiếp tục tại đây”', path: '/help/messaging', fragment: 'continue-here' },
        ],
      },
      {
        heading: 'Gỡ cài đặt',
        where: 'desktop',
        steps: [
          'Mở **Phiên bắt đầu ở nơi khác**.',
          'Ở dòng của tài khoản đó, nhấn **Gỡ cài đặt**.',
          'Nhấn tiếp **Nhấn lần nữa để gỡ cài đặt**.',
        ],
        points: [
          'Các hook mà phiên đang chạy đã nạp sẽ ngừng hoạt động trước; sau đó Claude Code gỡ plugin.',
        ],
      },
    ],
  },
];

/** Vietnamese Help topics (docs/I18N.md "Help"), by topic id. */
export const VI_TOPICS_A: Partial<Record<string, HelpTopicSource>> = Object.fromEntries(
  TOPICS.map((t) => [t.id, t]),
);
